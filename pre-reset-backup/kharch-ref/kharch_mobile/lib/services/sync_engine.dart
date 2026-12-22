import 'dart:convert';
import '../data/local_db.dart';
import 'api_service.dart';

class SyncEngine {
  static final SyncEngine instance = SyncEngine._internal();
  SyncEngine._internal();

  bool _isFlushing = false;

  Future<int> flushOutbox() async {
    if (_isFlushing || ApiService.instance.token == null) return 0;
    _isFlushing = true;
    int synced = 0;

    try {
      final pending = await LocalDb.instance.getPendingOutboxEvents();
      for (final row in pending) {
        final eventId = row['eventId'] as String;
        final eventType = row['eventType'] as String;
        final payload = jsonDecode(row['payloadJson'] as String) as Map<String, dynamic>;

        try {
          switch (eventType) {
            case 'ADD_TXN':
              await ApiService.instance.post('/api/transactions', payload);
              break;
            case 'UPDATE_TXN':
              final id = payload['id'];
              await ApiService.instance.patch('/api/transactions/$id', payload);
              break;
            case 'DELETE_TXN':
              final id = payload['id'];
              await ApiService.instance.delete('/api/transactions/$id');
              break;
            case 'CONVERT_INBOX':
              await ApiService.instance.post('/api/inbox/convert', payload);
              break;
            case 'DISMISS_INBOX':
              await ApiService.instance.post('/api/inbox/dismiss', payload);
              break;
            case 'PAYMENT_ATTEMPT':
              await ApiService.instance.post('/api/payment-attempts', payload);
              break;
            default:
              break;
          }
          await LocalDb.instance.markOutboxDone(eventId);
          synced++;
        } catch (_) {
          await LocalDb.instance.incrementOutboxRetry(eventId);
          break; // Stop FIFO flush on network/server failure
        }
      }
    } finally {
      _isFlushing = false;
    }

    return synced;
  }
}
