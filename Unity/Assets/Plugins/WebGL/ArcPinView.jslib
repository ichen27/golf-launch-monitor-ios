mergeInto(LibraryManager.library, {
  ArcPinView: function (x, y, depth, horizontal, rise, pitch) {
    var canvas = Module['canvas'];
    if (canvas && canvas.dispatchEvent) {
      canvas.dispatchEvent(new CustomEvent('arc-pin-view', {
        detail: { x: x, y: y, depth: depth, horizontal: horizontal, rise: rise, pitch: pitch }
      }));
    }
  }
});
