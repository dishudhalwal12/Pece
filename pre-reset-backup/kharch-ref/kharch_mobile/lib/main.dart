import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'providers/app_state.dart';
import 'screens/dashboard_screen.dart';
import 'screens/login_screen.dart';
import 'theme/arcade_theme.dart';
import 'widgets/cute_coin_loader.dart';
import 'widgets/kharch_logo.dart';

void main() async {
  WidgetsFlutterBinding.ensureInitialized();

  // Neo-Brutalist Light canvas navigation bar & status bar styling
  SystemChrome.setSystemUIOverlayStyle(
    const SystemUiOverlayStyle(
      statusBarColor: Colors.transparent,
      statusBarIconBrightness: Brightness.dark,
      systemNavigationBarColor: ArcadeTheme.lightCanvas,
      systemNavigationBarIconBrightness: Brightness.dark,
    ),
  );

  final appState = AppState();
  runApp(KharchApp(appState: appState));
}

class KharchApp extends StatefulWidget {
  final AppState appState;

  const KharchApp({super.key, required this.appState});

  @override
  State<KharchApp> createState() => _KharchAppState();
}

class _KharchAppState extends State<KharchApp> {
  @override
  void initState() {
    super.initState();
    widget.appState.init();
  }

  @override
  Widget build(BuildContext context) {
    return ListenableBuilder(
      listenable: widget.appState,
      builder: (context, _) {
        return MaterialApp(
          title: 'Kharch',
          debugShowCheckedModeBanner: false,
          theme: ArcadeTheme.lightTheme,
          themeMode: ThemeMode.light,
          home: !widget.appState.isInitialized
              ? Scaffold(
                  backgroundColor: ArcadeTheme.canvas(context),
                  body: const Center(
                    child: Column(
                      mainAxisAlignment: MainAxisAlignment.center,
                      children: [
                        KharchLogo(size: 72),
                        SizedBox(height: 24),
                        CuteCoinLoader(
                          message: 'Compiling your transactions...',
                          coinSize: 28,
                        ),
                      ],
                    ),
                  ),
                )
              : widget.appState.isAuthenticated
                  ? DashboardScreen(appState: widget.appState)
                  : LoginScreen(appState: widget.appState),
        );
      },
    );
  }
}
