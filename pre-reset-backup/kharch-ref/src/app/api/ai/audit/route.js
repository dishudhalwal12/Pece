import { NextResponse } from 'next/server';
import { connectDB } from '@/lib/mongodb';
import { getAuthenticatedUser, unauthorized } from '@/lib/auth';
import Transaction from '@/models/Transaction';

export const dynamic = 'force-dynamic';

/**
 * POST /api/ai/audit
 * Privacy-preserving BYOK Gemini Monthly Financial Audit.
 * Aggregates anonymized totals only — zero raw SMS or PII transmitted.
 */
export async function POST(request) {
  const auth = await getAuthenticatedUser(request);
  if (!auth) return unauthorized();

  const apiKey = request.headers.get('x-gemini-api-key')?.trim();
  if (!apiKey) {
    return NextResponse.json(
      { message: 'Bring Your Own Key (x-gemini-api-key header) is required' },
      { status: 400 }
    );
  }

  await connectDB();

  try {
    const since = new Date(Date.now() - 30 * 24 * 60 * 60 * 1000);
    const txns = await Transaction.find({
      userId: auth.user._id,
      date: { $gte: since },
    })
      .select('type txnKind amount importance')
      .lean();

    let totalIncome = 0;
    let totalExpense = 0;
    let totalInvested = 0;
    const importanceTotals = { essential: 0, moderate: 0, low_value: 0 };

    for (const t of txns) {
      const amt = Number(t.amount) || 0;
      if (t.txnKind === 'INVESTMENT' || t.type === 'investment') {
        totalInvested += amt;
      } else if (t.type === 'income' || t.txnKind === 'INCOME') {
        totalIncome += amt;
      } else if (t.type === 'expense' && t.txnKind !== 'SELF_TRANSFER') {
        totalExpense += amt;
        if (t.importance && importanceTotals[t.importance] !== undefined) {
          importanceTotals[t.importance] += amt;
        }
      }
    }

    const anonymizedSummary = {
      periodDays: 30,
      totalIncome,
      totalExpense,
      totalInvested,
      savingsRatePct:
        totalIncome > 0
          ? Number((((totalIncome - totalExpense) / totalIncome) * 100).toFixed(1))
          : 0,
      importanceBreakdown: importanceTotals,
    };

    const prompt = `You are a concise personal finance coach for an Indian user. Based ONLY on these anonymized 30-day INR totals: ${JSON.stringify(anonymizedSummary)}, give 3 short, practical bullet-point insights.`;

    const geminiRes = await fetch(
      `https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-flash:generateContent?key=${encodeURIComponent(apiKey)}`,
      {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          contents: [{ parts: [{ text: prompt }] }],
        }),
      }
    );

    if (!geminiRes.ok) {
      return NextResponse.json(
        { message: 'Gemini API request failed', status: geminiRes.status },
        { status: 502 }
      );
    }

    const geminiJson = await geminiRes.json();
    const insights =
      geminiJson?.candidates?.[0]?.content?.parts?.[0]?.text ||
      'No insights generated.';

    return NextResponse.json({
      success: true,
      summary: anonymizedSummary,
      insights,
    });
  } catch (error) {
    return NextResponse.json(
      { message: 'AI audit failed', error: error.message },
      { status: 500 }
    );
  }
}
