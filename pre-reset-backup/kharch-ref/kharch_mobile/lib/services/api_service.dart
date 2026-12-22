import 'dart:convert';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:http/http.dart' as http;
import 'package:shared_preferences/shared_preferences.dart';
import 'native_bridge.dart';

class ApiService {
  // Built-in environment URL loaded at compile-time / env via String.fromEnvironment
  static const String envBackendUrl = String.fromEnvironment(
    'BACKEND_URL',
    defaultValue: 'https://kharch2026.vercel.app',
  );

  static const String _keyBaseUrl = 'kharch_api_base_url';
  static const String _keyToken = 'kharch_auth_token';
  static const String _keyDeviceToken = 'kharch_device_token';

  final FlutterSecureStorage _storage = const FlutterSecureStorage();
  String _baseUrl = envBackendUrl;
  String? _token;
  String? _deviceToken;

  static final ApiService instance = ApiService._internal();
  ApiService._internal();

  String get baseUrl => _baseUrl;
  String? get token => _token;

  Future<void> init() async {
    final prefs = await SharedPreferences.getInstance();
    _baseUrl = prefs.getString(_keyBaseUrl) ?? envBackendUrl;
    _token = await _storage.read(key: _keyToken);
    _deviceToken = await _storage.read(key: _keyDeviceToken);

    // Guarantee native config sync & flush on every app startup
    final effectiveNativeToken = (_deviceToken != null && _deviceToken!.isNotEmpty)
        ? _deviceToken!
        : _token;
    if (effectiveNativeToken != null && effectiveNativeToken.isNotEmpty) {
      await prefs.setString(_keyToken, _token ?? effectiveNativeToken);
      await NativeBridge.saveServerConfig(effectiveNativeToken, _baseUrl);
      await NativeBridge.flushPendingNotifications();
    }

    if (_token != null && (_deviceToken == null || _deviceToken!.isEmpty)) {
      // Fetch long-lived DeviceToken in background without blocking startup
      ensureDeviceTokenAndSync();
    }
  }

  Future<void> ensureDeviceTokenAndSync() async {
    if (_token == null || _token!.isEmpty) return;
    try {
      final res = await post('/api/companion/token', {
        'deviceName': 'Android Companion',
      });
      final newDeviceToken = res['token']?.toString();
      if (newDeviceToken != null && newDeviceToken.isNotEmpty) {
        _deviceToken = newDeviceToken;
        await _storage.write(key: _keyDeviceToken, value: newDeviceToken);
        await NativeBridge.saveServerConfig(newDeviceToken, _baseUrl);
        await NativeBridge.flushPendingNotifications();
      }
    } catch (_) {
      // Fallback remains _token if companion token endpoint fails
    }
  }

  Future<void> setBaseUrl(String url) async {
    _baseUrl = url.trim().replaceAll(RegExp(r'/+$'), '');
    final prefs = await SharedPreferences.getInstance();
    await prefs.setString(_keyBaseUrl, _baseUrl);
    final effectiveNativeToken = (_deviceToken != null && _deviceToken!.isNotEmpty)
        ? _deviceToken!
        : _token;
    if (effectiveNativeToken != null && effectiveNativeToken.isNotEmpty) {
      await NativeBridge.saveServerConfig(effectiveNativeToken, _baseUrl);
    }
  }

  Future<void> setToken(String? token) async {
    _token = token;
    final prefs = await SharedPreferences.getInstance();
    if (token == null) {
      _deviceToken = null;
      await _storage.delete(key: _keyToken);
      await _storage.delete(key: _keyDeviceToken);
      await prefs.remove(_keyToken);
      await NativeBridge.saveServerConfig('', _baseUrl);
    } else {
      await _storage.write(key: _keyToken, value: token);
      await prefs.setString(_keyToken, token);
      final effectiveNativeToken = (_deviceToken != null && _deviceToken!.isNotEmpty)
          ? _deviceToken!
          : token;
      await NativeBridge.saveServerConfig(effectiveNativeToken, _baseUrl);
      await NativeBridge.flushPendingNotifications();
      if (_deviceToken == null || _deviceToken!.isEmpty) {
        ensureDeviceTokenAndSync();
      }
    }
  }

  Map<String, String> _buildHeaders() {
    final headers = <String, String>{
      'Content-Type': 'application/json',
      'Accept': 'application/json',
    };
    if (_token != null && _token!.isNotEmpty) {
      headers['Authorization'] = 'Bearer $_token';
      // Also send cookie header for endpoints relying on cookie-parser
      headers['Cookie'] = 'token=$_token';
    }
    return headers;
  }

  Future<Map<String, dynamic>> get(String endpoint) async {
    final uri = Uri.parse('$_baseUrl$endpoint');
    try {
      final response = await http
          .get(uri, headers: _buildHeaders())
          .timeout(const Duration(seconds: 25));
      return _processResponse(response);
    } catch (e) {
      return {'error': 'Network error: ${e.toString()}', 'status': 500};
    }
  }

  Future<Map<String, dynamic>> post(String endpoint, Map<String, dynamic> body) async {
    final uri = Uri.parse('$_baseUrl$endpoint');
    try {
      final response = await http
          .post(uri, headers: _buildHeaders(), body: jsonEncode(body))
          .timeout(const Duration(seconds: 25));
      return _processResponse(response);
    } catch (e) {
      return {'error': 'Network error: ${e.toString()}', 'status': 500};
    }
  }

  Future<Map<String, dynamic>> put(String endpoint, Map<String, dynamic> body) async {
    final uri = Uri.parse('$_baseUrl$endpoint');
    try {
      final response = await http
          .put(uri, headers: _buildHeaders(), body: jsonEncode(body))
          .timeout(const Duration(seconds: 25));
      return _processResponse(response);
    } catch (e) {
      return {'error': 'Network error: ${e.toString()}', 'status': 500};
    }
  }

  Future<Map<String, dynamic>> patch(String endpoint, Map<String, dynamic> body) async {
    final uri = Uri.parse('$_baseUrl$endpoint');
    try {
      final response = await http
          .patch(uri, headers: _buildHeaders(), body: jsonEncode(body))
          .timeout(const Duration(seconds: 25));
      return _processResponse(response);
    } catch (e) {
      return {'error': 'Network error: ${e.toString()}', 'status': 500};
    }
  }

  Future<Map<String, dynamic>> delete(String endpoint) async {
    final uri = Uri.parse('$_baseUrl$endpoint');
    try {
      final response = await http
          .delete(uri, headers: _buildHeaders())
          .timeout(const Duration(seconds: 25));
      return _processResponse(response);
    } catch (e) {
      return {'error': 'Network error: ${e.toString()}', 'status': 500};
    }
  }

  Map<String, dynamic> _processResponse(http.Response response) {
    // Extract token from Set-Cookie header if present
    String? cookieToken;
    final setCookie = response.headers['set-cookie'];
    if (setCookie != null) {
      final match = RegExp(r'token=([^;]+)').firstMatch(setCookie);
      if (match != null) {
        cookieToken = match.group(1);
      }
    }

    try {
      final decoded = jsonDecode(response.body);
      if (response.statusCode >= 200 && response.statusCode < 300) {
        if (decoded is Map<String, dynamic>) {
          if (decoded['token'] == null && cookieToken != null) {
            decoded['token'] = cookieToken;
          }
          return decoded;
        } else if (decoded is List) {
          return {'data': decoded, 'status': response.statusCode};
        }
        return {'success': true, 'token': cookieToken, 'status': response.statusCode};
      }
      final msg = decoded is Map && decoded['message'] != null
          ? decoded['message']
          : 'Request failed (${response.statusCode})';
      return {'error': msg, 'status': response.statusCode};
    } catch (e) {
      if (response.statusCode >= 200 && response.statusCode < 300) {
        return {'success': true, 'token': cookieToken, 'status': response.statusCode};
      }
      return {'error': 'Invalid server response: ${response.body}', 'status': response.statusCode};
    }
  }
}
