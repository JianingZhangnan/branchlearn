// Deterministic subtree spans keep sibling trees disjoint; merge edges do not affect placement.
(() => {
  function layoutTree(nodes) {
    const width = 220,
      height = 94,
      gapX = 25,
      gapY = 72;
    const map = new Map(
      nodes.map((n) => [n.id, { ...n, children: [], span: width }]),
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
        width,
        n.children.reduce((sum, c) => sum + measure(c), 0) +
          Math.max(0, n.children.length - 1) * gapX,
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
    function place(n, left, depth) {
      if (placed.has(n.id)) return;
      placed.add(n.id);
      n.x = left + (n.span - width) / 2;
      n.y = depth * (height + gapY);
      n.width = width;
      n.height = height;
      let x = left;
      for (const child of n.children) {
        place(child, x, depth + 1);
        x += child.span + gapX;
      }
    }
    let x = 0;
    for (const root of roots) {
      place(root, x, 0);
      x += root.span + gapX;
    }
    return [...map.values()];
  }
  window.BranchLearnLayout = layoutTree;
})();
