// The displays, as JSON in the same global top-left points window-info.js reports windows in: osascript -l JavaScript scripts/qa/displays.js
// Each: {"x", "y", "w", "h"}. A second display to the left of the main one has a negative x. Used by the QA rig's --window mode to
// say whether a window is on any display (docs/knowledge/qa.md).
ObjC.import("AppKit");
function run(argv) {
  var screens = $.NSScreen.screens;
  var main = screens.objectAtIndex(0).frame; // the first screen is the one with the menu bar; its bottom-left is the origin
  var out = [];
  for (var i = 0; i < screens.count; i++) {
    var f = screens.objectAtIndex(i).frame;
    out.push({ x: f.origin.x, y: main.size.height - (f.origin.y + f.size.height), w: f.size.width, h: f.size.height });
  }
  return JSON.stringify(out);
}
