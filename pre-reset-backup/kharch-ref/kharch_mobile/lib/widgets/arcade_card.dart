import 'package:flutter/material.dart';
import '../theme/arcade_theme.dart';

class ArcadeCard extends StatelessWidget {
  final Widget child;
  final Color? fillColor;
  final Color? borderColor;
  final Offset shadowOffset;
  final EdgeInsetsGeometry padding;
  final double radius;
  final VoidCallback? onTap;
  final bool isHero;

  const ArcadeCard({
    super.key,
    required this.child,
    this.fillColor,
    this.borderColor,
    this.shadowOffset = const Offset(0, 4),
    this.padding = const EdgeInsets.all(16),
    this.radius = ArcadeTheme.cornerRadius,
    this.onTap,
    this.isHero = false,
  });

  @override
  Widget build(BuildContext context) {
    final useHeroStyle = isHero || fillColor != null;
    final container = Container(
      padding: padding,
      decoration: useHeroStyle
          ? ArcadeTheme.neoBox(
              fillColor: fillColor ?? ArcadeTheme.lightSurface,
              borderColor: borderColor ?? ArcadeTheme.pureBlack,
              radius: radius,
              shadowOffset: shadowOffset,
            )
          : ArcadeTheme.quietBox(
              fillColor: ArcadeTheme.lightSurface,
              borderColor: borderColor ?? ArcadeTheme.lightBorderSubtle,
              radius: radius,
            ),
      child: child,
    );

    if (onTap == null) return container;

    return GestureDetector(
      onTap: onTap,
      child: container,
    );
  }
}
