import './globals.css';

export const metadata = {
  title: 'Kharch — Cute, Futuristic Personal Finance for Android',
  description:
    'Open-source Android personal finance app with on-device UPI & bank SMS tracking, offline SQLite sync, and zero ads.',
};

export const viewport = {
  themeColor: '#F8F3E8',
  width: 'device-width',
  initialScale: 1,
};

export default function RootLayout({ children }) {
  return (
    <html lang="en">
      <head>
        <link key="font-pre-1" rel="preconnect" href="https://fonts.googleapis.com" />
        <link key="font-pre-2" rel="preconnect" href="https://fonts.gstatic.com" crossOrigin="anonymous" />
        <link
          key="font-css"
          href="https://fonts.googleapis.com/css2?family=Instrument+Sans:wght@400;500;600;700&family=Jost:wght@600;700;800&family=Source+Code+Pro:wght@500;600&display=swap"
          rel="stylesheet"
        />
      </head>
      <body
        className="min-h-screen antialiased bg-[#F8F3E8] text-[#111111] selection:bg-[#D7F64A] selection:text-[#111111]"
        style={{ fontFamily: '"Instrument Sans", sans-serif' }}
      >
        {children}
      </body>
    </html>
  );
}
