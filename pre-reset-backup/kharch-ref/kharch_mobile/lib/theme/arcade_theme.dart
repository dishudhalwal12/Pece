import 'package:flutter/material.dart';

class ArcadeTheme {
  // Exact Stitch / Figma Design Tokens
  static const Color acidYellow = Color(0xFFD7F64A); // neon-lime
  static const Color limeTint = Color(0xFFFAFFE1);
  static const Color punchPink = Color(0xFFE9509B); // hot-pink
  static const Color punchPinkLight = Color(0xFFFFECF1); // pink-tint
  static const Color pinkInk = Color(0xFFB01E6E);
  static const Color arcadeGreen = Color(0xFF39C98A); // mint-green
  static const Color mintTint = Color(0xFFBFFFD8);
  static const Color mintInk = Color(0xFF006C45);
  static const Color arcadeViolet = Color(0xFF8B6CE8);
  static const Color deepViolet = Color(0xFF6D4CC9);
  static const Color neonCyan = Color(0xFF3AB8C8);

  // Warm Cream & Soft Cream Surfaces
  static const Color lightCanvas = Color(0xFFF8F3E8); // warm-cream (Level 0)
  static const Color lightSurface = Color(0xFFFFFBEF); // soft-cream (Level 1)
  static const Color lightSurfaceElevated = Color(0xFFF5F0E5);
  static const Color lightBorderSubtle = Color(0xFFE7E2D7);
  static const Color lightBorderVariant = Color(0xFFCAC6BC);
  static const Color lightTextPrimary = Color(0xFF111111); // deep-black
  static const Color lightTextSecondary = Color(0xFF615E56);

  // Legacy aliases mapped to exact tokens
  static const Color darkCanvas = lightCanvas;
  static const Color darkCanvasBg = lightCanvas;
  static const Color darkCard = lightSurface;
  static const Color darkCardLight = lightSurfaceElevated;
  static const Color cardWhite = lightSurface;
  static const Color pureBlack = Color(0xFF111111);
  static const Color pureWhite = Color(0xFFFFFFFF);
  static const Color creamWhite = lightSurface;
  static const Color slateMuted = Color(0xFF84909C);
  static const Color slateDark = lightTextSecondary;
  static const Color textDark = lightTextPrimary;

  // Border & Radius Specs
  static const double borderWidth = 2.0;
  static const double subtleBorderWidth = 1.0;
  static const double cornerRadius = 16.0;
  static const double heroRadius = 20.0;
  static const double pillRadius = 9999.0;

  static bool isDark(BuildContext context) => false;

  static Color canvas(BuildContext context) => lightCanvas;
  static Color surface(BuildContext context) => lightSurface;
  static Color surfaceElevated(BuildContext context) => lightSurfaceElevated;
  static Color border(BuildContext context) => pureBlack;
  static Color borderSubtle(BuildContext context) => lightBorderSubtle;
  static Color textPrimary(BuildContext context) => lightTextPrimary;
  static Color textSecondary(BuildContext context) => lightTextSecondary;
  static Color accent(BuildContext context) => acidYellow;
  static Color accentSoft(BuildContext context) => limeTint;
  static Color debit(BuildContext context) => punchPink;
  static Color debitSoft(BuildContext context) => punchPinkLight;

  /// Level 2 (Featured & Tactile Arcade): 0 4px 0 #111111 hard offset shadow
  static List<BoxShadow> neoShadow({
    Offset offset = const Offset(0, 4),
    Color? color,
  }) {
    return [
      BoxShadow(
        color: color ?? pureBlack,
        offset: offset,
        blurRadius: 0,
        spreadRadius: 0,
      ),
    ];
  }

  /// Level 2 BoxDecoration (2px #111111 border + 0 4px 0 #111111 shadow)
  static BoxDecoration neoBox({
    Color? fillColor,
    Color? borderColor,
    double radius = cornerRadius,
    Offset shadowOffset = const Offset(0, 4),
    Color? shadowColor,
  }) {
    return BoxDecoration(
      color: fillColor ?? lightSurface,
      borderRadius: BorderRadius.circular(radius),
      border: Border.all(
        color: borderColor ?? pureBlack,
        width: borderWidth,
      ),
      boxShadow: neoShadow(offset: shadowOffset, color: shadowColor),
    );
  }

  /// Level 1 Quiet Surface BoxDecoration (1px #E7E2D7 border, zero shadow)
  static BoxDecoration quietBox({
    Color? fillColor,
    Color? borderColor,
    double radius = cornerRadius,
  }) {
    return BoxDecoration(
      color: fillColor ?? lightSurface,
      borderRadius: BorderRadius.circular(radius),
      border: Border.all(
        color: borderColor ?? lightBorderSubtle,
        width: subtleBorderWidth,
      ),
    );
  }

  static ThemeData get lightTheme => ThemeData(
        useMaterial3: true,
        brightness: Brightness.light,
        scaffoldBackgroundColor: lightCanvas,
        cardColor: lightSurface,
        dividerColor: lightBorderSubtle,
        colorScheme: const ColorScheme.light(
          primary: acidYellow,
          onPrimary: pureBlack,
          secondary: punchPink,
          onSecondary: pureBlack,
          tertiary: arcadeGreen,
          onTertiary: pureBlack,
          surface: lightSurface,
          onSurface: pureBlack,
          error: Color(0xFFDE3730),
          onError: Colors.white,
          outline: pureBlack,
        ),
        appBarTheme: const AppBarTheme(
          backgroundColor: lightCanvas,
          foregroundColor: pureBlack,
          elevation: 0,
          scrolledUnderElevation: 0,
        ),
      );

  static ThemeData get darkTheme => lightTheme;

  static TextStyle get arcadeTitle => const TextStyle(
        fontWeight: FontWeight.w700,
        fontSize: 22,
        letterSpacing: -0.2,
        color: pureBlack,
      );

  static TextStyle get arcadeScore => const TextStyle(
        fontWeight: FontWeight.w700,
        fontSize: 32,
        letterSpacing: -0.5,
        fontFeatures: [FontFeature.tabularFigures()],
        color: pureBlack,
      );

  static TextStyle get arcadeLabel => const TextStyle(
        fontWeight: FontWeight.w600,
        fontSize: 12,
        letterSpacing: 0.1,
        color: pureBlack,
      );

  static TextStyle get bodyBold => const TextStyle(
        fontWeight: FontWeight.w600,
        fontSize: 15,
        color: pureBlack,
      );
}
