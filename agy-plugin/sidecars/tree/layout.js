// Roots share a vertical main column; child subtrees grow to the right.
(() => {
  function layoutTree(nodes) {
    const width = 220,
      height = 94,
      gapX = 64,
      gapY = 24;
    const map = new Map(
      nodes.map((n) => [n.id, { ...n, children: [], span: height }]),
    );
    const roots = [];
    for (const n of map.values()) {
      const p = map.get(n.mount_parent);
      if (p && p !== n) p.children.push(n);
      else roots.push(n);
    }
    const compare = (a, b) => a.id.localeCompare(b.id, "en", { numeric: true });
    roots.sort(compare);
    const visited = new Set();
    function measure(n) {
      if (visited.has(n.id)) return 0;
      visited.add(n.id);
      n.children.sort(compare);
      n.span = Math.max(
        height,
        n.children.reduce((sum, c) => sum + measure(c), 0) +
          Math.max(0, n.children.length - 1) * gapY,
      );
      return n.span;
    }
    for (const root of roots) measure(root);
    for (const n of map.values())
      if (!visited.has(n.id)) {
        roots.push(n);
        measure(n);
      }
    const placed = new Set();
    function place(n, top, depth) {
      if (placed.has(n.id)) return;
      placed.add(n.id);
      n.x = 32 + depth * (width + gapX);
      n.y = top;
      n.width = width;
      n.height = height;
      let y = top;
      for (const child of n.children) {
        place(child, y, depth + 1);
        y += child.span + gapY;
      }
    }
    let y = 20;
    for (const root of roots) {
      place(root, y, 0);
      y += root.span + 42;
    }
    return [...map.values()];
  }
  window.BranchLearnLayout = layoutTree;
})();
