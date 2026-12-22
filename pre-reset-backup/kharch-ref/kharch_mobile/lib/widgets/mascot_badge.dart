import 'package:flutter/material.dart';
import '../theme/arcade_theme.dart';

enum MascotType {
  hero,
  charmCoinHero,
  charmVault,
  charmSunglassesCoin,
}

class MascotBadge extends StatelessWidget {
  final double size;
  final MascotType type;
  final bool showBorder;

  const MascotBadge({
    super.key,
    this.size = 64,
    this.type = MascotType.charmCoinHero,
    this.showBorder = true,
  });

  String get _assetPath {
    switch (type) {
      case MascotType.hero:
        return 'assets/mascot_hero.jpg';
      case MascotType.charmCoinHero:
        return 'assets/charm_coin_hero.jpg';
      case MascotType.charmVault:
        return 'assets/charm_vault.jpg';
      case MascotType.charmSunglassesCoin:
        return 'assets/charm_sunglasses_coin.jpg';
    }
  }

  @override
  Widget build(BuildContext context) {
    return Container(
      width: size,
      height: size,
      decoration: BoxDecoration(
        color: Colors.white,
        borderRadius: BorderRadius.circular(size * 0.24),
        border: showBorder
            ? Border.all(
                color: ArcadeTheme.border(context),
                width: ArcadeTheme.borderWidth,
              )
            : null,
        boxShadow: showBorder
            ? ArcadeTheme.neoShadow(
                offset: const Offset(2, 2),
                color: ArcadeTheme.border(context),
              )
            : null,
      ),
      clipBehavior: Clip.antiAlias,
      child: Image.asset(
        _assetPath,
        fit: BoxFit.cover,
      ),
    );
  }
}
