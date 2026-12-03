// Invented forest only. Executes the shipped layout and SVG renderer.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import vm from 'node:vm';
const [directory,scenario]=process.argv.slice(2);
class Element {
  constructor(tag){this.tag=tag;this.attrs={};this.dataset={};this.children=[];this.listeners={};
    this.classList={toggle:(name,on)=>{const set=new Set((this.attrs.class||'').split(' '));on?set.add(name):set.delete(name);this.attrs.class=[...set].join(' ');}};}
  setAttribute(k,v){this.attrs[k]=String(v);}
  append(...els){this.children.push(...els);}
  replaceChildren(){this.children=[];}
  addEventListener(k,f){this.listeners[k]=f;}
  querySelectorAll(selector){return this.children.filter(e=>(e.attrs.class||'').split(' ').includes(selector.slice(1)));}
}
const group=new Element('g'),svg=new Element('svg');
svg.querySelector=()=>group;svg.clientWidth=1100;svg.clientHeight=800;
svg.getBoundingClientRect=()=>({left:0,top:0});svg.setPointerCapture=()=>{};
const sandbox={console,window:{},document:{createElementNS:(_,tag)=>new Element(tag)},
  ResizeObserver:class{observe(){}}};
for(const file of ['layout.js','graph.js'])vm.runInNewContext(fs.readFileSync(directory+'/'+file,'utf8'),sandbox);
const parent={'1':'','1.1':'1','2':'','3':'','3.1':'3','4':'','5':'','6':'','6.1':'6','6.2':'6','6.2.1':'6.2','6.2.1.1':'6.2.1','7':'','10':''};
const nodes=Object.entries(parent).map(([id,mount_parent])=>({id,mount_parent,title:'Invented '+id,parent_ids:mount_parent?[mount_parent]:[]})).reverse();
nodes.find(n=>n.id==='7').parent_ids=['6.1','6.2.1.1'];
const edges=nodes.filter(n=>n.mount_parent).map(n=>({source:n.mount_parent,target:n.id,kind:'tree'}));
edges.push({source:'6.1',target:'7',kind:'merge'},{source:'6.2.1.1',target:'7',kind:'merge'},
  {source:'1.1',target:'6.2.1',kind:'merge'});
const original=JSON.stringify(nodes),selects=[],opens=[];
const graph=new sandbox.window.BranchLearnGraph(svg,id=>selects.push(id),id=>opens.push(id));
graph.render(nodes,edges,'7');assert.equal(JSON.stringify(nodes),original,'Renderer changed archive identity');
const placed=graph.nodes,map=new Map(placed.map(n=>[n.id,n]));
if(scenario==='placement'){
  const roots=['1','2','3','4','5','6','7','10'].map(id=>map.get(id));
  assert.equal(new Set(roots.map(n=>n.x)).size,1,'Roots must share one column');
  for(let i=1;i<roots.length;i++)assert(roots[i].y>roots[i-1].y,'Numeric root order');
  for(const a of placed)for(const b of placed)if(a.id<b.id)
    assert(a.x+a.width<=b.x||b.x+b.width<=a.x||a.y+a.height<=b.y||b.y+b.height<=a.y,`${a.id}/${b.id} overlap`);
  for(const n of placed)if(n.mount_parent){const p=map.get(n.mount_parent);assert(n.x>p.x+p.width,'Child must expand right');}
  for(const root of roots){const next=roots[roots.indexOf(root)+1];if(!next)continue;
    for(const n of placed)if(n.id.startsWith(root.id+'.'))assert(n.y+n.height<next.y,'Later root intersects previous subtree');}
  assert.equal(map.get('6.1').x,map.get('6.2').x);assert(map.get('6.1').y<map.get('6.2').y);
}else if(scenario==='routing'){
  const paths=group.children.filter(e=>e.tag==='path');assert.equal(paths.length,edges.length);
  assert.equal(paths.filter(p=>p.attrs.class.includes('merge')).length,3);
  for(const path of paths){
    const values=path.attrs.d.match(/-?\d+(?:\.\d+)?/g).map(Number);let points=[];
    if(path.attrs.d.includes('C')){
      const [x0,y0,x1,y1,x2,y2,x3,y3]=values;
      for(let i=0;i<=160;i++){const t=i/160,u=1-t;points.push([u*u*u*x0+3*u*u*t*x1+3*u*t*t*x2+t*t*t*x3,u*u*u*y0+3*u*u*t*y1+3*u*t*t*y2+t*t*t*y3]);}
    }else{
      for(let i=2;i<values.length;i+=2){const a=values.slice(i-2,i),b=values.slice(i,i+2);
        for(let j=0;j<=160;j++)points.push([a[0]+(b[0]-a[0])*j/160,a[1]+(b[1]-a[1])*j/160]);}
    }
    for(const [x,y]of points)for(const n of placed)
      assert(!(x>n.x+8&&x<n.x+n.width-8&&y>n.y+8&&y<n.y+n.height-8),`Edge crosses ${n.id} text area`);
  }
  assert(group.children.filter(e=>e.tag==='g').every(e=>!e.attrs.transform.includes('rotate')));
}else if(scenario==='controls'){
  const card=group.children.find(e=>e.dataset.id==='6.2.1');
  card.listeners.click();assert.deepEqual(selects,['6.2.1']);assert.deepEqual(opens,[]);
  card.listeners.dblclick();assert.deepEqual(opens,['6.2.1']);
  graph.select('7');assert(group.children.filter(e=>e.dataset.id==='6.1'||e.dataset.id==='6.2.1.1').every(e=>e.attrs.class.includes('source')));
  graph.fit();const fit={...graph.transform};graph.zoom(1.25);assert(graph.transform.k>fit.k);
  graph.focus('7');const focused={...graph.transform};
  svg.listeners.keydown({target:svg,key:'ArrowDown',preventDefault(){}});assert.notEqual(graph.transform.y,focused.y);
  svg.listeners.wheel({deltaY:100,clientX:200,clientY:100,preventDefault(){}});assert(graph.transform.k<focused.k);
}else throw Error('Unknown scenario');
console.log(JSON.stringify({scenario,pass:true}));
