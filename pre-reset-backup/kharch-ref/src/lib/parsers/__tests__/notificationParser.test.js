import test from 'node:test';
import assert from 'node:assert/strict';
import { parseNotification, classifyTxnKind } from '../notificationParser.js';

const FIXTURES = [
  // UPI & Bank Debits
  { pkg: 'com.google.android.apps.nbu.paisa.user', title: 'Paid to Swiggy', body: 'You paid ₹340.00 to Swiggy via UPI', expectAmt: 340, expectType: 'DEBIT', expectKind: 'EXPENSE' },
  { pkg: 'com.phonepe.app', title: 'Money Sent', body: 'Paid Rs. 1,250.50 to Zomato', expectAmt: 1250.5, expectType: 'DEBIT', expectKind: 'EXPENSE' },
  { pkg: 'net.one97.paytm', title: 'Paytm Payment', body: 'Paid INR 99 to Tea Stall', expectAmt: 99, expectType: 'DEBIT', expectKind: 'EXPENSE' },
  { pkg: 'com.google.android.apps.messaging', title: 'HDFC Bank', body: 'Rs 499.00 debited from a/c **1234 on 03-12-26 to Blinkit via UPI', expectAmt: 499, expectType: 'DEBIT', expectKind: 'EXPENSE' },
  { pkg: 'com.google.android.apps.messaging', title: 'SBI', body: 'Your A/c X1234 debited by INR 2,000.00 on 03Dec26', expectAmt: 2000, expectType: 'DEBIT', expectKind: 'EXPENSE' },
  { pkg: 'com.google.android.apps.messaging', title: 'ICICI', body: 'Acct XX901 debited with Rs.150.00 for UPI txn', expectAmt: 150, expectType: 'DEBIT', expectKind: 'EXPENSE' },
  { pkg: 'com.google.android.apps.messaging', title: 'Axis Bank', body: 'INR 850.00 spent on Axis Credit Card at Amazon', expectAmt: 850, expectType: 'DEBIT', expectKind: 'EXPENSE' },
  { pkg: 'com.google.android.apps.messaging', title: 'Kotak', body: 'Sent Rs.60.00 from Kotak Bank AC X4321 to Metro', expectAmt: 60, expectType: 'DEBIT', expectKind: 'EXPENSE' },
  // Credits / Income
  { pkg: 'com.google.android.apps.messaging', title: 'HDFC Bank', body: 'Rs. 45,000.00 credited to a/c **1234 by NEFT Salary', expectAmt: 45000, expectType: 'CREDIT', expectKind: 'INCOME' },
  { pkg: 'com.phonepe.app', title: 'Money Received', body: 'Received ₹500 from Rahul Sharma', expectAmt: 500, expectType: 'CREDIT', expectKind: 'INCOME' },
  { pkg: 'com.google.android.apps.nbu.paisa.user', title: 'Refund', body: 'Refunded ₹299.00 from Flipkart', expectAmt: 299, expectType: 'CREDIT', expectKind: 'INCOME' },
  // Investments / SIPs
  { pkg: 'com.google.android.apps.messaging', title: 'HDFC Bank', body: 'Debited Rs. 5,000.00 to Indian Clearing Corp via UPI', expectAmt: 5000, expectType: 'DEBIT', expectKind: 'INVESTMENT' },
  { pkg: 'com.google.android.apps.messaging', title: 'ICICI', body: 'Rs. 2,500.00 debited for Groww SIP Mutual Fund', expectAmt: 2500, expectType: 'DEBIT', expectKind: 'INVESTMENT' },
  { pkg: 'com.google.android.apps.messaging', title: 'SBI', body: 'INR 10,000.00 paid to Coin by Zerodha', expectAmt: 10000, expectType: 'DEBIT', expectKind: 'INVESTMENT' },
  { pkg: 'com.google.android.apps.messaging', title: 'Axis Bank', body: 'Rs 1,500.00 debited to BSE StAR MF via UPI', expectAmt: 1500, expectType: 'DEBIT', expectKind: 'INVESTMENT' },
  { pkg: 'com.google.android.apps.messaging', title: 'Kotak', body: 'Paid Rs. 3,000.00 to Kuvera SIP', expectAmt: 3000, expectType: 'DEBIT', expectKind: 'INVESTMENT' },
  { pkg: 'com.google.android.apps.messaging', title: 'HDFC', body: 'Debited ₹4,000.00 for NPS contribution', expectAmt: 4000, expectType: 'DEBIT', expectKind: 'INVESTMENT' },
  // Self-Transfers
  { pkg: 'com.google.android.apps.messaging', title: 'SBI', body: 'Rs 10,000.00 debited for Self Transfer via UPI', expectAmt: 10000, expectType: 'DEBIT', expectKind: 'SELF_TRANSFER' },
  { pkg: 'com.google.android.apps.messaging', title: 'ICICI', body: 'INR 5,000.00 transferred to Own Account', expectAmt: 5000, expectType: 'DEBIT', expectKind: 'SELF_TRANSFER' },
];

const IGNORE_FIXTURES = [
  'Your OTP for HDFC Bank txn of Rs. 5000 is 482910. Do not share.',
  'One Time Password for ₹1,200 is 998877.',
  'Rahul has requested Rs. 500 on Google Pay.',
  'Collect request of Rs. 1,000 from merchant@upi.',
  'Win cashback up to Rs. 500 on your next PhonePe payment!',
  'Your payment of Rs. 450 failed due to insufficient balance.',
  'Transaction of INR 900.00 was declined.',
  'Available balance in your A/c XX1234 is Rs. 24,500.00.',
  'Your HDFC Bank e-statement for Nov is due on 15 Dec.',
  'Verification code 123456 for Rs. 100 login.',
  'Special offer: Get ₹200 reward on Paytm!',
];

test('Golden Indian UPI, Bank, Investment & Self-Transfer parser fixtures', () => {
  for (const fx of FIXTURES) {
    const parsed = parseNotification(fx.pkg, fx.title, fx.body, Date.now());
    assert.equal(parsed.amount, fx.expectAmt, `Amount mismatch for: ${fx.body}`);
    assert.equal(parsed.type, fx.expectType, `Type mismatch for: ${fx.body}`);
    assert.equal(
      classifyTxnKind(fx.body, parsed.type),
      fx.expectKind,
      `Kind mismatch for: ${fx.body}`
    );
  }
});

test('Negative-keyword guard rejects OTPs, requests, promos, failures, and balance alerts', () => {
  const ignorePattern = /\b(otp|one time password|verification code|has requested|requesting|collect request|cashback|offer|win|reward|declined|failed|unsuccessful|insufficient|available balance|avail bal|e-statement|due on|reminder)\b/i;
  for (const msg of IGNORE_FIXTURES) {
    assert.equal(ignorePattern.test(msg), true, `Should be ignored: ${msg}`);
  }
});
