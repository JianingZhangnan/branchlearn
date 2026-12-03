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
  function routeMerge(a, b, nodes) {
    const start = [a.x + a.width + 12, a.y + a.height / 2],
      end = [b.x - 12, b.y + b.height / 2];
    const xs = [...new Set([0, ...nodes.flatMap(n => [n.x - 12, n.x + n.width + 12]),
      Math.max(...nodes.map(n => n.x + n.width)) + 32, start[0], end[0]])].sort((a,b)=>a-b);
    const ys = [...new Set([0, ...nodes.flatMap(n => [n.y - 12, n.y + n.height + 12]),
      Math.max(...nodes.map(n => n.y + n.height)) + 24, start[1], end[1]])].sort((a,b)=>a-b);
    const clear = (x1,y1,x2,y2) => !nodes.some(n => {
      const l=n.x-5,r=n.x+n.width+5,t=n.y-5,b=n.y+n.height+5;
      return x1===x2 ? x1>l&&x1<r&&Math.max(y1,y2)>t&&Math.min(y1,y2)<b
        : y1>t&&y1<b&&Math.max(x1,x2)>l&&Math.min(x1,x2)<r;
    });
    const key = (i,j) => `${i},${j}`;
    const si=xs.indexOf(start[0]),sj=ys.indexOf(start[1]),ei=xs.indexOf(end[0]),ej=ys.indexOf(end[1]);
    const pending=[{i:si,j:sj,cost:0}], best=new Map([[key(si,sj),0]]), previous=new Map();
    while(pending.length) {
      pending.sort((a,b)=>(a.cost+Math.abs(xs[a.i]-end[0])+Math.abs(ys[a.j]-end[1]))-
        (b.cost+Math.abs(xs[b.i]-end[0])+Math.abs(ys[b.j]-end[1])) || a.i-b.i || a.j-b.j);
      const p=pending.shift(),pk=key(p.i,p.j);
      if(p.cost!==best.get(pk)) continue;
      if(p.i===ei&&p.j===ej) {
        const points=[[xs[p.i],ys[p.j]]];let current=pk;
        while(previous.has(current)) {const q=previous.get(current);points.push([xs[q.i],ys[q.j]]);current=key(q.i,q.j);}
        points.reverse();
        return [[a.x+a.width,start[1]],...points,[b.x,end[1]]];
      }
      for(const [i,j] of [[p.i-1,p.j],[p.i+1,p.j],[p.i,p.j-1],[p.i,p.j+1]]) {
        if(i<0||j<0||i>=xs.length||j>=ys.length||!clear(xs[p.i],ys[p.j],xs[i],ys[j])) continue;
        const cost=p.cost+Math.abs(xs[i]-xs[p.i])+Math.abs(ys[j]-ys[p.j]),k=key(i,j);
        if(cost<(best.get(k)??Infinity)) {best.set(k,cost);previous.set(k,p);pending.push({i,j,cost});}
      }
    }
    throw new Error("联合引用连线布局失败");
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
        if (!this.fitted && this.nodes.length) this.fit(true);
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
    fit(initial = false) {
      if (!this.nodes.length) return;
      const maxX = Math.max(...this.nodes.map((n) => n.x + n.width)),
        maxY = Math.max(...this.nodes.map((n) => n.y + n.height));
      const w = this.svg.clientWidth,
        h = this.svg.clientHeight;
      if (!w || !h) return;
      const k = initial ? Math.min(1,Math.max(0.85,(w-45)/maxX)) : Math.min(1, (w - 45) / maxX, (h - 70) / maxY);
      this.transform = { x: initial ? 12 : (w - maxX * k) / 2, y: 36, k: Math.max(0.05, k) };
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
        const x1 = a.x + a.width,
          y1 = a.y + a.height / 2,
          x2 = b.x,
          y2 = b.y + b.height / 2;
        const sideTree = edge.kind !== "merge" && x2 > x1 && x2 - x1 <= 64;
        const bend = (x2-x1)/2;
        const points = sideTree ? null : routeMerge(a,b,this.nodes);
        const p = element("path", {
          d: sideTree ? `M ${x1} ${y1} C ${x1+bend} ${y1}, ${x2-bend} ${y2}, ${x2} ${y2}`
            : points.map(([x,y],i)=>`${i?"L":"M"} ${x} ${y}`).join(" "),
          class: `edge ${edge.kind}`,
        });
        p.dataset.target = edge.target;
        p.append(
          element("title", {}, edge.kind === "merge" ? "联合引用" : "树归属"),
        );
        this.group.append(p);
        // The existing legend and path title identify merge edges; floating
        // labels must not paint over a node's title in this vertical forest.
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
      if (!this.fitted) this.fit(true);
      else this.apply();
    }
    reset() {
      this.fitted = false;
      this.selected = "";
    }
  }
  window.BranchLearnGraph = TreeGraph;
})();
