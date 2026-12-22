import NotificationEvent from '../models/NotificationEvent';
import PaymentAttempt from '../models/PaymentAttempt';
import Transaction from '../models/Transaction';
import ExpenseTitle from '../models/ExpenseTitle';
import Space from '../models/Space';
import MerchantMapping from '../models/MerchantMapping';

/**
 * Calculates string similarity between two names/VPAs
 */
function isCounterpartySimilar(name1, name2) {
  if (!name1 || !name2) return false;
  const clean1 = name1.toLowerCase().replace(/[^a-z0-9]/g, '');
  const clean2 = name2.toLowerCase().replace(/[^a-z0-9]/g, '');

  if (clean1.length === 0 || clean2.length === 0) return false;
  if (clean1.includes(clean2) || clean2.includes(clean1)) return true;

  // Simple token overlap
  const tokens1 = name1.toLowerCase().split(/\s+/).filter((t) => t.length > 2);
  const tokens2 = name2.toLowerCase().split(/\s+/).filter((t) => t.length > 2);
  const common = tokens1.filter((t) => tokens2.includes(t));
  return common.length > 0;
}

/**
 * Formats canonical title display name
 */
function formatDisplayName(str) {
  return str
    .split(' ')
    .filter(Boolean)
    .map((w) => w.charAt(0).toUpperCase() + w.slice(1).toLowerCase())
    .join(' ');
}

/**
 * Runs matching engine on a single notification event
 */
async function processNotificationEvent(event) {
  if (event.status === 'LINKED' || event.status === 'DISMISSED') {
    return { matched: false, reason: 'Already resolved' };
  }

  // Find candidate open PaymentAttempts within ±5 minute window
  const eventTime = new Date(event.timestamp).getTime();
  const windowMs = 5 * 60 * 1000;
  const minTime = new Date(eventTime - windowMs);
  const maxTime = new Date(eventTime + windowMs);

  const candidateAttempts = await PaymentAttempt.find({
    userId: event.userId,
    status: { $in: ['PENDING', 'UNKNOWN', 'SUBMITTED'] },
    linkedTransactionId: { $exists: false },
    amount: event.amount,
    initiatedAt: { $gte: minTime, $lte: maxTime },
  });

  if (!candidateAttempts || candidateAttempts.length === 0) {
    event.matchConfidence = 'LOW';
    await event.save();

    // Check MerchantMapping for suggestion
    if (event.counterparty) {
      const mapping = await MerchantMapping.findOne({
        userId: event.userId,
        identifierKey: event.counterparty.toLowerCase().trim(),
      });
      if (mapping) {
        return { matched: false, confidence: 'LOW', suggestion: mapping };
      }
    }

    return { matched: false, confidence: 'LOW' };
  }

  // Evaluate candidate attempts
  let bestAttempt = null;
  let highestConfidence = 'LOW';

  for (const attempt of candidateAttempts) {
    const attemptTime = new Date(attempt.initiatedAt).getTime();
    const diffMs = Math.abs(eventTime - attemptTime);

    const cpMatch =
      isCounterpartySimilar(event.counterparty, attempt.payeeName) ||
      isCounterpartySimilar(event.counterparty, attempt.payeeVpa);

    // HIGH confidence: exact amount + within 2 mins + counterparty match
    if (diffMs <= 2 * 60 * 1000 && cpMatch) {
      bestAttempt = attempt;
      highestConfidence = 'HIGH';
      break;
    }

    // MEDIUM confidence: exact amount + within 5 mins
    if (diffMs <= 5 * 60 * 1000) {
      if (highestConfidence !== 'HIGH') {
        bestAttempt = attempt;
        highestConfidence = 'MEDIUM';
      }
    }
  }

  if (highestConfidence === 'HIGH' && bestAttempt) {
    // AUTO-MERGE into Transaction
    const defaultSpace =
      (await Space.findOne({ userId: event.userId, isDefault: true })) ||
      (await Space.findOne({ userId: event.userId }));

    if (!defaultSpace) {
      // Space unavailable, mark medium for manual resolution
      event.matchConfidence = 'MEDIUM';
      event.matchedPaymentAttemptId = bestAttempt.paymentAttemptId;
      await event.save();
      return { matched: true, confidence: 'MEDIUM' };
    }

    const titleStr = bestAttempt.title || bestAttempt.category || event.counterparty || bestAttempt.payeeName || 'UPI Payment';
    const importanceStr = bestAttempt.importance || 'moderate';
    const noteStr = bestAttempt.note || `Auto-matched UPI payment (${event.counterparty || bestAttempt.payeeName || ''})`.trim();
    const normalizedName = titleStr.toLowerCase().trim();

    let canonicalTitle = await ExpenseTitle.findOne({
      spaceId: defaultSpace._id,
      normalizedName,
    });

    if (!canonicalTitle) {
      canonicalTitle = new ExpenseTitle({
        userId: event.userId,
        spaceId: defaultSpace._id,
        normalizedName,
        displayName: formatDisplayName(titleStr),
      });
      await canonicalTitle.save();
    }

    const txType = event.type === 'CREDIT' ? 'income' : 'expense';

    const transaction = new Transaction({
      userId: event.userId,
      spaceId: defaultSpace._id,
      type: txType,
      amount: event.amount,
      titleId: canonicalTitle._id,
      importance: txType === 'expense' ? importanceStr : undefined,
      date: event.timestamp,
      note: noteStr,
    });

    await transaction.save();

    // Mark both records as LINKED
    event.status = 'LINKED';
    event.matchConfidence = 'HIGH';
    event.linkedTransactionId = transaction._id;
    event.linkedPaymentAttemptId = bestAttempt.paymentAttemptId;
    await event.save();

    bestAttempt.status = 'SUCCESS';
    bestAttempt.linkedTransactionId = transaction._id;
    await bestAttempt.save();

    // Auto-learn merchant mapping
    const vpaKey = (bestAttempt.payeeVpa || '').toLowerCase().trim();
    const cpKey = (event.counterparty || '').toLowerCase().trim();
    for (const key of [vpaKey, cpKey].filter(Boolean)) {
      await MerchantMapping.findOneAndUpdate(
        { userId: event.userId, identifierKey: key },
        {
          $set: {
            canonicalTitle: titleStr,
            spaceId: defaultSpace._id,
            importance: 'moderate',
            lastUsedAt: new Date(),
          },
          $inc: { usageCount: 1 },
          $setOnInsert: { userId: event.userId, identifierKey: key },
        },
        { upsert: true, new: true }
      ).catch(() => {});
    }

    return { matched: true, confidence: 'HIGH', transactionId: transaction._id };
  } else if (highestConfidence === 'MEDIUM' && bestAttempt) {
    // Surface as MEDIUM confidence possible match in Inbox
    event.matchConfidence = 'MEDIUM';
    event.matchedPaymentAttemptId = bestAttempt.paymentAttemptId;
    await event.save();
    return { matched: true, confidence: 'MEDIUM', attemptId: bestAttempt.paymentAttemptId };
  } else {
    event.matchConfidence = 'LOW';
    await event.save();
    return { matched: false, confidence: 'LOW' };
  }
}

/**
 * Batch matching engine: fetches candidate PaymentAttempts & MerchantMappings
 * in 2 batch queries for the entire sync batch, eliminating N+1 queries.
 */
async function processNotificationBatch(userId, events) {
  if (!Array.isArray(events) || events.length === 0) return { autoMergedCount: 0 };

  const timestamps = events.map((e) => new Date(e.timestamp).getTime());
  const windowMs = 5 * 60 * 1000;
  const minTime = new Date(Math.min(...timestamps) - windowMs);
  const maxTime = new Date(Math.max(...timestamps) + windowMs);

  const [candidateAttempts] = await Promise.all([
    PaymentAttempt.find({
      userId,
      status: { $in: ['PENDING', 'UNKNOWN', 'SUBMITTED'] },
      linkedTransactionId: { $exists: false },
      initiatedAt: { $gte: minTime, $lte: maxTime },
    }),
    MerchantMapping.find({ userId }).lean(),
  ]);

  let autoMergedCount = 0;
  const eventBulkOps = [];

  for (const event of events) {
    if (event.status === 'LINKED' || event.status === 'DISMISSED') continue;
    const eventTime = new Date(event.timestamp).getTime();

    const matches = candidateAttempts.filter((attempt) => {
      if (attempt.amount !== event.amount) return false;
      const diff = Math.abs(eventTime - new Date(attempt.initiatedAt).getTime());
      return diff <= windowMs;
    });

    if (matches.length === 0) {
      eventBulkOps.push({
        updateOne: {
          filter: { _id: event._id },
          update: { $set: { matchConfidence: 'LOW' } },
        },
      });
      continue;
    }

    // Only run full transaction creation for events that have a candidate match
    const res = await processNotificationEvent(event);
    if (res.matched && res.confidence === 'HIGH') {
      autoMergedCount++;
    }
  }

  if (eventBulkOps.length > 0) {
    await NotificationEvent.bulkWrite(eventBulkOps, { ordered: false });
  }

  return { autoMergedCount };
}

export {
  processNotificationEvent,
  processNotificationBatch,
  isCounterpartySimilar,
};
