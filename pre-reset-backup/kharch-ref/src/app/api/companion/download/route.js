import { NextResponse } from 'next/server';

export const dynamic = 'force-dynamic';

export async function GET() {
  const latestUrl =
    process.env.LATEST_APK_URL ||
    'https://github.com/Vishi2006/Kharch/releases/latest/download/kharch-arm64-v8a.apk';

  return NextResponse.redirect(latestUrl, { status: 302 });
}
