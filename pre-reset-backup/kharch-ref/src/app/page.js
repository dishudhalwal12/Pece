import Link from 'next/link';

const PROJECT_CARDS = [
  {
    tag: '01 · AUTO-TRACK',
    title: 'Passive UPI & Bank SMS Capture',
    desc: 'Reads PhonePe, GPay, Paytm, BHIM, and bank SMS alerts on-device using Android NotificationListenerService + WorkManager retry queue.',
    accent: 'bg-[#D7F64A]',
    badge: 'On-Device',
  },
  {
    tag: '02 · SCAN & PAY',
    title: 'Signature-Safe UPI QR Payments',
    desc: 'Uses Google Play Services Code Scanner (0 MB bundled ML weight) and preserves NPCI cryptographic merchant signatures verbatim.',
    accent: 'bg-[#E9509B] text-white',
    badge: '0 MB ML',
  },
  {
    tag: '03 · OFFLINE-FIRST',
    title: '0ms SQLite Outbox & 90-Day Cache',
    desc: 'Every manual log or payment attempt writes to local sqflite immediately and flushes FIFO when you are back online.',
    accent: 'bg-[#39C98A]',
    badge: 'SQLite',
  },
  {
    tag: '04 · AUTO-SIP',
    title: 'Smart Expense & Investment Split',
    desc: 'Automatically separates EXPENSE, INCOME, SELF_TRANSFER, and INVESTMENT (Zerodha, Groww, ICCL, Kuvera, NPS) so SIPs never inflate spend.',
    accent: 'bg-[#FAFFE1]',
    badge: 'AMFI NAV',
  },
  {
    tag: '05 · BYOK AI',
    title: 'Zero-PII Monthly Money Audit',
    desc: 'Bring your own Gemini API key to get 3 practical insights from anonymized 30-day totals—never raw SMS or account numbers.',
    accent: 'bg-[#FFECF1]',
    badge: 'Privacy',
  },
  {
    tag: '06 · CHECK-IN',
    title: 'Simple Monthly Bank Check-in',
    desc: 'Compare your actual bank balance against tracked spend in seconds without drowning in accounting jargon.',
    accent: 'bg-[#BFFFD8]',
    badge: 'Clarity',
  },
];

const PILLARS = [
  {
    num: '01',
    title: 'Privacy by Architecture',
    body: 'OTPs, collect requests, cashback promos, and personal chats are rejected on your phone before any network call. Raw alert text auto-expires in 7 days.',
  },
  {
    num: '02',
    title: '19.8 MB Lean Footprint',
    body: 'Split-per-ABI arm64-v8a release builds with R8 shrinking and Play Services scanning keep the app fast and lightweight.',
  },
  {
    num: '03',
    title: '100% Open Source',
    body: 'MIT licensed. Inspect every line of Kotlin, Flutter, and Next.js serverless code, or self-host your own instance on Vercel + MongoDB.',
  },
];

const FAQS = [
  {
    q: 'Which APK file should I download for my Android phone?',
    a: 'Download app-arm64-v8a-release.apk (19.8 MB) for 95%+ of modern Android phones. Use app-armeabi-v7a-release.apk (17.4 MB) only for older 32-bit devices.',
  },
  {
    q: 'Why does Kharch ask for Notification Access?',
    a: 'That is how Kharch automatically captures UPI and bank alerts in the background—even when the app is closed—without needing bank logins or account aggregators.',
  },
  {
    q: 'Android 13–15 says "Restricted setting" when enabling Auto-Track. How do I fix it?',
    a: 'Open Kharch Settings → tap "Allow restricted settings" (opens App Info) → tap the top-right ⋮ menu → Allow restricted settings → then turn on Auto-Track UPI.',
  },
  {
    q: 'Does Kharch read my OTPs or personal WhatsApp messages?',
    a: 'No. Kharch runs an early negative-keyword guard on your device that immediately discards OTPs, verification codes, promos, failed payments, and non-financial chats.',
  },
  {
    q: 'Is there a web app or is Kharch mobile-only?',
    a: 'Kharch is now 100% Android-first (Flutter + native Kotlin). This website hosts the project info page and the serverless API backend used by the mobile app.',
  },
];

export default function HomePage() {
  return (
    <div className="min-h-screen bg-[#F8F3E8] text-[#111111]">
      {/* Floating Pill Navbar (two26.studio pattern) */}
      <header className="sticky top-4 z-50 px-4">
        <nav className="max-w-5xl mx-auto flex items-center justify-between bg-[#FFFBEF]/95 backdrop-blur-sm border-2 border-[#111111] rounded-full px-3 py-2 shadow-[0_4px_0_#111111]">
          <div className="hidden sm:flex items-center gap-2">
            <a
              href="#features"
              className="px-3.5 py-1.5 rounded-full text-xs font-semibold hover:bg-[#F5F0E5] transition-colors"
            >
              Features
            </a>
            <a
              href="#pillars"
              className="px-3.5 py-1.5 rounded-full text-xs font-semibold hover:bg-[#F5F0E5] transition-colors"
            >
              Privacy
            </a>
            <a
              href="#faq"
              className="px-3.5 py-1.5 rounded-full text-xs font-semibold hover:bg-[#F5F0E5] transition-colors"
            >
              FAQ
            </a>
          </div>

          <Link href="/" className="flex items-center gap-2.5 px-2">
            <span className="w-8 h-8 rounded-lg bg-[#D7F64A] border-2 border-[#111111] flex items-center justify-center font-bold text-base shadow-[0_2px_0_#111111]">
              ₹
            </span>
            <span
              className="font-bold text-lg tracking-tight"
              style={{ fontFamily: '"Jost", sans-serif' }}
            >
              Kharch
            </span>
          </Link>

          <div className="flex items-center gap-2">
            <a
              href="https://github.com/Vishi2006/Kharch"
              target="_blank"
              rel="noreferrer"
              className="hidden sm:inline-flex px-3.5 py-1.5 rounded-full text-xs font-semibold border border-[#CAC6BC] hover:bg-[#F5F0E5] transition-colors"
            >
              GitHub
            </a>
            <a
              href="/api/companion/download"
              className="inline-flex items-center gap-1.5 px-4 py-2 rounded-full text-xs font-bold bg-[#D7F64A] text-[#111111] border-2 border-[#111111] shadow-[0_2px_0_#111111] active:translate-y-0.5 transition-transform"
            >
              Download APK
            </a>
          </div>
        </nav>
      </header>

      <main className="max-w-5xl mx-auto px-4 pt-14 pb-24 space-y-24">
        {/* Hero Section */}
        <section className="text-center space-y-6 pt-4">
          <div className="inline-flex items-center gap-2 px-3.5 py-1 rounded-full bg-[#FFECF1] border border-[#111111] text-xs font-semibold text-[#B01E6E]">
            <span className="w-2 h-2 rounded-full bg-[#E9509B]" />
            v3.0 Open-Source Android Release · 19.8 MB
          </div>

          <h1
            className="text-4xl sm:text-6xl font-extrabold tracking-tight leading-[1.05] uppercase"
            style={{ fontFamily: '"Jost", sans-serif' }}
          >
            Tracking Money,
            <br />
            <span className="inline-block bg-[#D7F64A] px-3 py-0.5 rounded-xl border-2 border-[#111111] shadow-[0_4px_0_#111111] mt-2">
              Looking Good
            </span>
          </h1>

          <p className="max-w-xl mx-auto text-base sm:text-lg text-[#615E56] font-medium">
            A cute, futuristic, retro-arcade personal finance app for Android.
            Auto-tracks UPI &amp; bank SMS alerts on-device with offline SQLite
            sync and zero ads.
          </p>

          <div className="flex flex-wrap items-center justify-center gap-3 pt-2">
            <a
              href="/api/companion/download"
              className="px-6 py-3.5 rounded-2xl text-sm font-bold bg-[#D7F64A] text-[#111111] border-2 border-[#111111] shadow-[0_4px_0_#111111] hover:-translate-y-0.5 transition-transform"
            >
              Download Android APK (arm64)
            </a>
            <a
              href="https://github.com/Vishi2006/Kharch/releases"
              target="_blank"
              rel="noreferrer"
              className="px-6 py-3.5 rounded-2xl text-sm font-bold bg-[#FFFBEF] text-[#111111] border-2 border-[#111111] shadow-[0_4px_0_#111111] hover:-translate-y-0.5 transition-transform"
            >
              All Split APKs &amp; Checksums
            </a>
          </div>
        </section>

        {/* About / Manifesto Band */}
        <section className="bg-[#FFFBEF] border-2 border-[#111111] rounded-3xl p-8 sm:p-12 shadow-[0_4px_0_#111111]">
          <p className="text-xs font-bold uppercase tracking-widest text-[#615E56] mb-3">
            The Philosophy
          </p>
          <h2
            className="text-2xl sm:text-3xl font-bold leading-snug"
            style={{ fontFamily: '"Jost", sans-serif' }}
          >
            Built for everyday Indians who want to know where their money went
            in 2 seconds—without bank logins, spreadsheets, or corporate fintech
            clutter.
          </h2>
        </section>

        {/* Selected Features / Capabilities Grid (two26.studio project-card pattern) */}
        <section id="features" className="space-y-8">
          <div className="flex flex-col sm:flex-row sm:items-end justify-between gap-2">
            <div>
              <p className="text-xs font-bold uppercase tracking-widest text-[#615E56]">
                Selected Capabilities
              </p>
              <h2
                className="text-3xl sm:text-4xl font-bold"
                style={{ fontFamily: '"Jost", sans-serif' }}
              >
                Everything Inside v3.0
              </h2>
            </div>
            <span className="text-xs font-semibold text-[#615E56]">
              Flutter + Native Kotlin + Next.js API
            </span>
          </div>

          <div className="grid grid-cols-1 md:grid-cols-2 gap-5">
            {PROJECT_CARDS.map((card) => (
              <article
                key={card.title}
                className="bg-[#FFFBEF] border border-[#E7E2D7] rounded-2xl p-6 flex flex-col justify-between gap-4 hover:border-[#111111] transition-colors"
              >
                <div className="space-y-3">
                  <div className="flex items-center justify-between">
                    <span
                      className="text-xs font-semibold text-[#615E56]"
                      style={{ fontFamily: '"Source Code Pro", monospace' }}
                    >
                      {card.tag}
                    </span>
                    <span
                      className={`px-2.5 py-0.5 rounded-full text-[11px] font-bold border border-[#111111] ${card.accent}`}
                    >
                      {card.badge}
                    </span>
                  </div>
                  <h3
                    className="text-xl font-bold"
                    style={{ fontFamily: '"Jost", sans-serif' }}
                  >
                    {card.title}
                  </h3>
                  <p className="text-sm text-[#615E56] leading-relaxed">
                    {card.desc}
                  </p>
                </div>
              </article>
            ))}
          </div>
        </section>

        {/* This Is Our Thing (3-Pillar Section) */}
        <section id="pillars" className="space-y-8">
          <h2
            className="text-3xl sm:text-4xl font-bold uppercase"
            style={{ fontFamily: '"Jost", sans-serif' }}
          >
            This Is Our Thing
          </h2>
          <div className="grid grid-cols-1 md:grid-cols-3 gap-5">
            {PILLARS.map((item) => (
              <div
                key={item.num}
                className="bg-[#FFFBEF] border-2 border-[#111111] rounded-2xl p-6 shadow-[0_4px_0_#111111] space-y-3"
              >
                <span
                  className="inline-block px-2.5 py-0.5 rounded-lg bg-[#39C98A] border border-[#111111] text-xs font-bold"
                  style={{ fontFamily: '"Source Code Pro", monospace' }}
                >
                  {item.num}
                </span>
                <h3
                  className="text-lg font-bold"
                  style={{ fontFamily: '"Jost", sans-serif' }}
                >
                  {item.title}
                </h3>
                <p className="text-sm text-[#615E56] leading-relaxed">
                  {item.body}
                </p>
              </div>
            ))}
          </div>
        </section>

        {/* FAQ Accordion */}
        <section id="faq" className="space-y-6">
          <h2
            className="text-3xl sm:text-4xl font-bold uppercase"
            style={{ fontFamily: '"Jost", sans-serif' }}
          >
            Things You Might Ask
          </h2>
          <div className="space-y-3">
            {FAQS.map((faq) => (
              <details
                key={faq.q}
                className="group bg-[#FFFBEF] border border-[#E7E2D7] rounded-2xl p-5 open:border-[#111111]"
              >
                <summary className="cursor-pointer list-none flex items-center justify-between font-bold text-base">
                  <span>{faq.q}</span>
                  <span className="ml-4 text-lg font-bold text-[#E9509B] group-open:rotate-45 transition-transform">
                    +
                  </span>
                </summary>
                <p className="pt-3 text-sm text-[#615E56] leading-relaxed">
                  {faq.a}
                </p>
              </details>
            ))}
          </div>
        </section>

        {/* Footer (two26.studio closing pattern) */}
        <footer className="bg-[#111111] text-[#FFFBEF] rounded-3xl p-8 sm:p-12 space-y-8">
          <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-6">
            <div className="space-y-2">
              <h2
                className="text-2xl sm:text-4xl font-bold"
                style={{ fontFamily: '"Jost", sans-serif' }}
              >
                Okay, that&apos;s enough scrolling.
              </h2>
              <p className="text-sm text-[#CAC6BC]">
                Grab the 19.8 MB Android APK or inspect the source on GitHub.
              </p>
            </div>
            <a
              href="/api/companion/download"
              className="shrink-0 inline-flex items-center justify-center px-6 py-3.5 rounded-2xl text-sm font-bold bg-[#D7F64A] text-[#111111] border-2 border-[#FFFBEF]"
            >
              Download Kharch v3.0
            </a>
          </div>

          <div className="pt-6 border-t border-[#2A2D34] flex flex-wrap items-center justify-between gap-4 text-xs text-[#CAC6BC]">
            <span>Kharch · MIT License · Handmade for Android</span>
            <div className="flex items-center gap-5">
              <a
                href="https://github.com/Vishi2006/Kharch"
                target="_blank"
                rel="noreferrer"
                className="hover:text-[#D7F64A]"
              >
                GitHub
              </a>
              <a
                href="https://github.com/Vishi2006/Kharch/blob/main/PRIVACY.md"
                target="_blank"
                rel="noreferrer"
                className="hover:text-[#D7F64A]"
              >
                Privacy
              </a>
              <a
                href="/api/health"
                className="hover:text-[#D7F64A]"
              >
                API Health
              </a>
            </div>
          </div>
        </footer>
      </main>
    </div>
  );
}
