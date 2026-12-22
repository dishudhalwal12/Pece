import { NextResponse } from 'next/server';
import { connectDB } from '@/lib/mongodb';
import { getAuthenticatedUser, unauthorized } from '@/lib/auth';
import Holding from '@/models/Holding';

export const dynamic = 'force-dynamic';

/**
 * GET /api/investments/nav?schemeCode=119551
 * Fetches and caches daily Mutual Fund NAV from free public AMFI/mfapi.in feed
 */
export async function GET(request) {
  const auth = await getAuthenticatedUser(request);
  if (!auth) return unauthorized();

  const { searchParams } = new URL(request.url);
  const schemeCode = searchParams.get('schemeCode')?.trim();
  if (!schemeCode) {
    return NextResponse.json({ message: 'schemeCode is required' }, { status: 400 });
  }

  try {
    const res = await fetch(`https://api.mfapi.in/mf/${encodeURIComponent(schemeCode)}/latest`, {
      next: { revalidate: 3600 },
    });
    if (!res.ok) {
      return NextResponse.json({ message: 'Failed to fetch NAV from AMFI feed' }, { status: 502 });
    }

    const data = await res.json();
    const latest = Array.isArray(data?.data) ? data.data[0] : null;
    const nav = latest ? parseFloat(latest.nav) : 0;

    if (nav > 0) {
      await connectDB();
      await Holding.findOneAndUpdate(
        { userId: auth.user._id, symbolOrSchemeCode: schemeCode },
        { $set: { lastNav: nav, lastNavUpdatedAt: new Date() } }
      ).catch(() => {});
    }

    return NextResponse.json({
      schemeCode,
      schemeName: data?.meta?.scheme_name || '',
      nav,
      date: latest?.date || null,
    });
  } catch (error) {
    return NextResponse.json({ message: 'NAV lookup error', error: error.message }, { status: 500 });
  }
}
