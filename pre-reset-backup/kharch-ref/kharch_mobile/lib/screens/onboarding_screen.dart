import 'package:flutter/material.dart';
import '../providers/app_state.dart';
import '../services/native_bridge.dart';
import '../theme/arcade_theme.dart';
import '../widgets/arcade_button.dart';
import '../widgets/arcade_card.dart';
import '../widgets/mascot_badge.dart';

class OnboardingScreen extends StatefulWidget {
  final AppState appState;
  final VoidCallback onComplete;

  const OnboardingScreen({
    super.key,
    required this.appState,
    required this.onComplete,
  });

  @override
  State<OnboardingScreen> createState() => _OnboardingScreenState();
}

class _OnboardingScreenState extends State<OnboardingScreen>
    with WidgetsBindingObserver {
  int _step = 0;
  bool _allowUpiApps = true;
  bool _allowBankSms = true;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    super.dispose();
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (state == AppLifecycleState.resumed) {
      widget.appState.checkNativePermissions();
    }
  }

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      backgroundColor: ArcadeTheme.lightCanvas,
      body: SafeArea(
        child: Padding(
          padding: const EdgeInsets.all(20),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              // Step Progress Indicator
              Row(
                children: List.generate(3, (i) {
                  final active = i <= _step;
                  return Expanded(
                    child: Container(
                      height: 6,
                      margin: EdgeInsets.only(right: i < 2 ? 8 : 0),
                      decoration: BoxDecoration(
                        color: active
                            ? ArcadeTheme.acidYellow
                            : ArcadeTheme.lightBorderSubtle,
                        borderRadius: BorderRadius.circular(100),
                        border: active
                            ? Border.all(color: ArcadeTheme.pureBlack, width: 1.5)
                            : null,
                      ),
                    ),
                  );
                }),
              ),
              const SizedBox(height: 24),
              Expanded(child: _buildStepBody()),
            ],
          ),
        ),
      ),
    );
  }

  Widget _buildStepBody() {
    switch (_step) {
      case 0:
        return Column(
          mainAxisAlignment: MainAxisAlignment.center,
          children: [
            const MascotBadge(size: 120, type: MascotType.charmSunglassesCoin),
            const SizedBox(height: 20),
            Text(
              'Every UPI spend, tracked automatically.',
              textAlign: TextAlign.center,
              style: ArcadeTheme.arcadeTitle.copyWith(fontSize: 24),
            ),
            const SizedBox(height: 14),
            ArcadeCard(
              child: Column(
                children: const [
                  _TrustRow(icon: Icons.code_rounded, text: '100% Open Source'),
                  SizedBox(height: 10),
                  _TrustRow(icon: Icons.block_rounded, text: 'Zero Ads or Data Selling'),
                  SizedBox(height: 10),
                  _TrustRow(
                    icon: Icons.shield_rounded,
                    text: 'OTPs & Personal Chats Ignored On-Device',
                  ),
                ],
              ),
            ),
            const Spacer(),
            ArcadeButton(
              text: 'Get Started',
              backgroundColor: ArcadeTheme.acidYellow,
              textColor: ArcadeTheme.pureBlack,
              width: double.infinity,
              onTap: () => setState(() => _step = 1),
            ),
          ],
        );
      case 1:
        return Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text('Choose What to Track', style: ArcadeTheme.arcadeTitle),
            const SizedBox(height: 8),
            const Text(
              'Android requires OS-level notification access to read payment alerts. Kharch filters everything on your phone, ignores OTPs and personal messages, and only saves payment amounts.',
              style: TextStyle(color: ArcadeTheme.lightTextSecondary, fontSize: 13),
            ),
            const SizedBox(height: 18),
            ArcadeCard(
              child: Column(
                children: [
                  SwitchListTile(
                    title: const Text('UPI Apps (GPay, PhonePe, Paytm)',
                        style: TextStyle(fontWeight: FontWeight.w600)),
                    value: _allowUpiApps,
                    onChanged: (v) => setState(() => _allowUpiApps = v),
                  ),
                  const Divider(height: 1),
                  SwitchListTile(
                    title: const Text('Bank SMS Alerts',
                        style: TextStyle(fontWeight: FontWeight.w600)),
                    value: _allowBankSms,
                    onChanged: (v) => setState(() => _allowBankSms = v),
                  ),
                ],
              ),
            ),
            const Spacer(),
            ArcadeButton(
              text: 'Continue to Setup',
              backgroundColor: ArcadeTheme.acidYellow,
              textColor: ArcadeTheme.pureBlack,
              width: double.infinity,
              onTap: () => setState(() => _step = 2),
            ),
            const SizedBox(height: 10),
            Center(
              child: TextButton(
                onPressed: widget.onComplete,
                child: const Text('Skip for now (Manual Mode)'),
              ),
            ),
          ],
        );
      default:
        return ListenableBuilder(
          listenable: widget.appState,
          builder: (context, _) {
            final granted = widget.appState.isNotificationListenerGranted;
            return Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text('Enable Auto-Track UPI', style: ArcadeTheme.arcadeTitle),
                const SizedBox(height: 8),
                const Text(
                  'On Android 13+, if the Kharch toggle is grayed out ("Restricted setting"), tap Step 1 below, then tap the top-right ⋮ menu → Allow restricted settings.',
                  style: TextStyle(color: ArcadeTheme.lightTextSecondary, fontSize: 13),
                ),
                const SizedBox(height: 18),
                ArcadeCard(
                  child: Column(
                    children: [
                      ArcadeButton(
                        text: '1. Allow Restricted Settings',
                        backgroundColor: ArcadeTheme.lightSurfaceElevated,
                        textColor: ArcadeTheme.pureBlack,
                        width: double.infinity,
                        onTap: () => NativeBridge.openAppInfoSettings(),
                      ),
                      const SizedBox(height: 12),
                      ArcadeButton(
                        text: granted
                            ? 'Auto-Track Enabled ✓'
                            : '2. Turn On Auto-Track UPI',
                        backgroundColor: granted
                            ? ArcadeTheme.arcadeGreen
                            : ArcadeTheme.acidYellow,
                        textColor: ArcadeTheme.pureBlack,
                        width: double.infinity,
                        onTap: () => widget.appState.openNotificationSettings(),
                      ),
                    ],
                  ),
                ),
                const Spacer(),
                ArcadeButton(
                  text: granted ? 'Enter Kharch' : 'Finish Later',
                  backgroundColor: ArcadeTheme.punchPink,
                  textColor: ArcadeTheme.pureWhite,
                  width: double.infinity,
                  onTap: widget.onComplete,
                ),
              ],
            );
          },
        );
    }
  }
}

class _TrustRow extends StatelessWidget {
  final IconData icon;
  final String text;

  const _TrustRow({required this.icon, required this.text});

  @override
  Widget build(BuildContext context) {
    return Row(
      children: [
        Icon(icon, size: 18, color: ArcadeTheme.pureBlack),
        const SizedBox(width: 10),
        Expanded(
          child: Text(
            text,
            style: const TextStyle(fontWeight: FontWeight.w600, fontSize: 13),
          ),
        ),
      ],
    );
  }
}
