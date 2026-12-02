(() => {
  const layoutTree = window.BranchLearnLayout;
  const NS = "http://www.w3.org/2000/svg";
  function element(tag, attrs = {}, text) {
    const el = document.createElementNS(NS, tag);
    for (const [k, v] of Object.entries(attrs)) el.setAttribute(k, v);
    if (text !== undefined) el.textContent = text;
    return el;
  }
  function short(s, n) {
    const c = Array.from(String(s || ""));
    return c.length > n ? c.slice(0, n).join("") + "…" : c.join("");
  }
  class TreeGraph {
    constructor(svg, onSelect, onOpen) {
      this.svg = svg;
      this.group = svg.querySelector("g");
      this.onSelect = onSelect;
      this.onOpen = onOpen;
      this.transform = { x: 20, y: 30, k: 1 };
      this.nodes = [];
      this.selected = "";
      this.drag = null;
      svg.addEventListener(
        "wheel",
        (e) => {
          e.preventDefault();
          const r = svg.getBoundingClientRect();
          this.zoom(
            Math.exp(-e.deltaY * 0.001),
            e.clientX - r.left,
            e.clientY - r.top,
          );
        },
        { passive: false },
      );
      svg.addEventListener("pointerdown", (e) => {
        if (e.target.closest(".tree-node")) return;
        this.drag = {
          x0: e.clientX,
          y0: e.clientY,
          tx: this.transform.x,
          ty: this.transform.y,
        };
        svg.setPointerCapture(e.pointerId);
      });
      svg.addEventListener("pointermove", (e) => {
        if (!this.drag) return;
        this.transform.x = this.drag.tx + e.clientX - this.drag.x0;
        this.transform.y = this.drag.ty + e.clientY - this.drag.y0;
        this.apply();
      });
      svg.addEventListener("pointerup", () => (this.drag = null));
      svg.addEventListener("pointercancel", () => (this.drag = null));
      svg.addEventListener("keydown", (e) => {
        if (e.target !== svg) return;
        const d = {
          ArrowLeft: [35, 0],
          ArrowRight: [-35, 0],
          ArrowUp: [0, 35],
          ArrowDown: [0, -35],
        }[e.key];
        if (d) {
          e.preventDefault();
          this.transform.x += d[0];
          this.transform.y += d[1];
          this.apply();
        } else if (e.key === "0") this.fit();
        else if (e.key === "+") this.zoom(1.2);
        else if (e.key === "-") this.zoom(1 / 1.2);
      });
      this.resize = new ResizeObserver(() => {
        if (!this.fitted && this.nodes.length) this.fit();
      });
      this.resize.observe(svg);
    }
    apply() {
      const t = this.transform;
      this.group.setAttribute(
        "transform",
        `translate(${t.x},${t.y}) scale(${t.k})`,
      );
    }
    zoom(factor, x = this.svg.clientWidth / 2, y = this.svg.clientHeight / 2) {
      const t = this.transform,
        k = Math.min(2.5, Math.max(0.12, t.k * factor));
      t.x = x - ((x - t.x) * k) / t.k;
      t.y = y - ((y - t.y) * k) / t.k;
      t.k = k;
      this.apply();
    }
    fit() {
      if (!this.nodes.length) return;
      const maxX = Math.max(...this.nodes.map((n) => n.x + n.width)),
        maxY = Math.max(...this.nodes.map((n) => n.y + n.height));
      const w = this.svg.clientWidth,
        h = this.svg.clientHeight;
      if (!w || !h) return;
      const k = Math.min(1, (w - 45) / maxX, (h - 85) / maxY);
      this.transform = { x: (w - maxX * k) / 2, y: 40, k: Math.max(0.05, k) };
      this.fitted = true;
      this.apply();
    }
    focus(id) {
      const n = this.nodes.find((n) => n.id === id);
      if (!n) return;
      const k = Math.max(0.7, this.transform.k);
      this.transform = {
        x: this.svg.clientWidth / 2 - (n.x + n.width / 2) * k,
        y: this.svg.clientHeight / 2 - (n.y + n.height / 2) * k,
        k,
      };
      this.apply();
    }
    select(id) {
      this.selected = id;
      this.highlight();
    }
    highlight(hover = this.selected) {
      const parents = new Set(
        this.nodes.find((n) => n.id === hover)?.parent_ids || [],
      );
      for (const g of this.group.querySelectorAll(".tree-node")) {
        g.classList.toggle("selected", g.dataset.id === this.selected);
        g.classList.toggle("source", parents.has(g.dataset.id));
      }
      for (const e of this.group.querySelectorAll(".edge"))
        e.classList.toggle("highlight", e.dataset.target === hover);
    }
    render(nodes, edges, latest) {
      this.nodes = layoutTree(nodes);
      this.group.replaceChildren();
      const map = new Map(this.nodes.map((n) => [n.id, n]));
      for (const edge of edges) {
        const a = map.get(edge.source),
          b = map.get(edge.target);
        if (!a || !b) continue;
        const x1 = a.x + a.width / 2,
          y1 = a.y + a.height,
          x2 = b.x + b.width / 2,
          y2 = b.y;
        const bend = Math.max(45, Math.abs(y2 - y1) / 2);
        const p = element("path", {
          d: `M ${x1} ${y1} C ${x1} ${y1 + bend}, ${x2} ${y2 - bend}, ${x2} ${y2}`,
          class: `edge ${edge.kind}`,
        });
        p.dataset.target = edge.target;
        p.append(
          element("title", {}, edge.kind === "merge" ? "联合引用" : "树归属"),
        );
        this.group.append(p);
        if (edge.kind === "merge")
          this.group.append(
            element(
              "text",
              { x: (x1 + x2) / 2 + 5, y: (y1 + y2) / 2, class: "edge-label" },
              "联合引用",
            ),
          );
      }
      for (const n of this.nodes) {
        const g = element("g", {
          transform: `translate(${n.x},${n.y})`,
          class: "tree-node",
          tabindex: "0",
          role: "button",
          "aria-label": `${n.id} ${n.title}`,
        });
        g.dataset.id = n.id;
        if (n.diagnosticVersion) g.dataset.version = n.diagnosticVersion;
        g.append(element("rect", { width: n.width, height: n.height }));
        g.append(element("text", { x: 13, y: 22, class: "node-id" }, n.id));
        g.append(
          element(
            "text",
            { x: 13, y: 47, class: "node-title" },
            short(n.title, 19),
          ),
        );
        const count = nodes.filter((c) => c.mount_parent === n.id).length;
        g.append(
          element(
            "text",
            { x: 13, y: 76, class: "node-meta" },
            n.fallback
              ? "⚠ 兜底挂载"
              : `${count} 个追问分支${n.parent_ids?.length ? " · 引用自 " + n.parent_ids.join(", ") : ""}`,
          ),
        );
        const flag =
          n.id === latest ? "最新" : n.parent_ids?.length > 1 ? "⑃ 合" : "";
        g.append(
          element(
            "text",
            {
              x: n.width - 13,
              y: 22,
              "text-anchor": "end",
              class: "node-flag",
            },
            flag,
          ),
        );
        g.append(element("title", {}, n.title));
        g.addEventListener("click", () => this.onSelect(n.id));
        g.addEventListener("dblclick", () => this.onOpen(n.id));
        g.addEventListener("keydown", (e) => {
          if (e.key === "Enter" || e.key === " ") {
            e.preventDefault();
            this.onSelect(n.id);
          }
        });
        g.addEventListener("mouseenter", () => this.highlight(n.id));
        g.addEventListener("mouseleave", () => this.highlight());
        this.group.append(g);
      }
      this.highlight();
      if (!this.fitted) this.fit();
      else this.apply();
    }
    reset() {
      this.fitted = false;
      this.selected = "";
    }
  }
  window.BranchLearnGraph = TreeGraph;
})();
