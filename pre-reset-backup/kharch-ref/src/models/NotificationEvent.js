import mongoose from 'mongoose';

const NotificationEventSchema = new mongoose.Schema(
  {
    userId: {
      type: mongoose.Schema.Types.ObjectId,
      ref: 'User',
      required: true,
      index: true,
    },
    deviceId: {
      type: String,
      default: 'default_companion_device',
    },
    idempotencyKey: {
      type: String,
      required: true,
      unique: true,
      index: true,
    },
    type: {
      type: String,
      enum: ['CREDIT', 'DEBIT', 'UNKNOWN'],
      default: 'UNKNOWN',
    },
    amount: {
      type: Number,
      required: true,
      min: 0,
    },
    counterparty: {
      type: String,
      trim: true,
      default: '',
    },
    referenceId: {
      type: String,
      trim: true,
    },
    timestamp: {
      type: Date,
      required: true,
    },
    timestampRoundedToMinute: {
      type: Date,
      required: true,
    },
    sourceApp: {
      type: String,
      required: true,
    },
    rawText: {
      type: String,
      required: true,
    },
    rawTextExpiresAt: {
      type: Date,
      default: () => new Date(Date.now() + 7 * 24 * 60 * 60 * 1000),
      index: { expireAfterSeconds: 0 },
    },
    txnKind: {
      type: String,
      enum: ['EXPENSE', 'INCOME', 'SELF_TRANSFER', 'INVESTMENT'],
      default: 'EXPENSE',
    },
    parseStatus: {
      type: String,
      enum: ['parsed', 'unparsed'],
      default: 'parsed',
    },
    status: {
      type: String,
      enum: ['UNMATCHED', 'LINKED', 'DISMISSED'],
      default: 'UNMATCHED',
      index: true,
    },
    matchConfidence: {
      type: String,
      enum: ['HIGH', 'MEDIUM', 'LOW'],
      default: 'LOW',
    },
    matchedPaymentAttemptId: {
      type: String,
    },
    linkedTransactionId: {
      type: mongoose.Schema.Types.ObjectId,
      ref: 'Transaction',
    },
    linkedPaymentAttemptId: {
      type: String,
    },
  },
  {
    timestamps: true,
  }
);

export default mongoose.models.NotificationEvent || mongoose.model('NotificationEvent', NotificationEventSchema);
