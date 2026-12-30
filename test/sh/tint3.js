// tint3.js: black layers coloured by Core Animation's own filters (osascript -l JavaScript tint3.js SECONDS)
ObjC.import('AppKit'); ObjC.import('QuartzCore');
function run(argv) {
  const app = $.NSApplication.sharedApplication; app.setActivationPolicy(0);
  const w = $.NSWindow.alloc.initWithContentRectStyleMaskBackingDefer($.NSMakeRect(60, 500, 900, 130), 3, 2, false);
  w.title = 'tint3'; const v = w.contentView; v.wantsLayer = true; let x = 20; const F = $.NSClassFromString('CAFilter');
  const src = $.NSAppearance.appearanceNamed('NSAppearanceNameVibrantLight').performSelectorWithObject('appearanceByApplyingTintColor:', $.NSColor.colorWithSRGBRedGreenBlueAlpha(1, 0.2, 0.1, 1)); $.NSAppearance.setCurrentAppearance(src);
  const st = $.NSClassFromString('NSAppearanceContentStyle').performSelector('sidebarContentStyle').copy; st.performSelectorWithObject('setTintColor:', $.NSColor.colorWithSRGBRedGreenBlueAlpha(1, 0.2, 0.1, 1));
  const cf = st.compositingFilterForTemplateContentOfType(1), m = cf.valueForKey('inputColorMatrix');
  const mk = (n, how, img) => { const l = $.CALayer.layer; l.frame = $.CGRectMake(x, 40, 50, 50);
    { const im = $.NSImage.imageWithSystemSymbolNameAccessibilityDescription('circle.fill', $()); l.contents = im; } 
    if (how) { const f = F.performSelectorWithObject('filterWithType:', how); f.setValueForKey(m, 'inputColorMatrix'); if (/Over/.test(how) || img == 2) l.compositingFilter = f; else l.filters = $([f]); }
    v.layer.addSublayer(l); const t = $.NSTextField.labelWithString(n); t.font = $.NSFont.systemFontOfSize(8); t.frame = $.NSMakeRect(x - 12, 10, 105, 14); v.addSubview(t); x += 105; };
  mk('plain', null); mk('colorMatrix', 'colorMatrix'); mk('vibrantCM filter', 'vibrantColorMatrix'); mk('vibrantCMSourceOver', 'vibrantColorMatrixSourceOver'); mk('img colorMatrix', 'colorMatrix', 1); mk('img vibrantCM comp', 'vibrantColorMatrix', 2); mk('img CMSourceOver', 'vibrantColorMatrixSourceOver', 1);
  w.makeKeyAndOrderFront($()); app.performSelectorWithObjectAfterDelay('terminate:', $(), +(argv[0] || 10)); app.run;
}
