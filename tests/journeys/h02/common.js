/* global keep */
// The cabins: id, name, price a night, sleeps, shore, heating, dogs allowed, hue.
const CABINS = [["alder","Alder Hut",62,2,"North shore","Wood stove",false,140],["bracken","Bracken Loft",71,2,"East shore","Wood stove",false,30],["curlew","Curlew Cottage",78,4,"North shore","Wood stove",true,200],
  ["dipper","Dipper Den",55,2,"South shore","Panel heaters",true,260],["eider","Eider Lodge",68,3,"East shore","Electric stove",true,90],["fern","Fern Shieling",84,4,"West shore","Wood stove",true,110],
  ["goosander","Goosander Barn",92,6,"West shore","Wood stove",true,10],["heron","Heron Nook",59,2,"East shore","Underfloor heating",false,220],["ivy","Ivy Bothy",88,3,"South shore","Wood stove",false,160],
  ["jackdaw","Jackdaw Croft",105,5,"North shore","Wood stove",true,300],["kestrel","Kestrel View",129,6,"North shore","Wood stove",false,50],["linnet","Linnet Cabin",74,2,"West shore","Electric stove",false,180],
  ["merlin","Merlin House",142,8,"South shore","Wood stove",true,240],["nuthatch","Nuthatch Pod",49,2,"South shore","Panel heaters",false,75]];
if (!keep().shortlist) keep({shortlist:"none", saved:[], note:"none", notes:{}, reserved:"no", enquiry:"no", visits:0});
const saved = () => keep().saved || [];
function save(id, on) { const s = saved().filter((x) => x !== id); if (on) s.push(id); keep({saved:s, shortlist: [...s].sort().join(",") || "none"}); header(); }
function header() {
  document.getElementById("head").innerHTML = `<div class="ad">Winter offer: three nights for two on selected stays. Terms apply.</div>
    <div class="top"><b>Tarnside Cabins</b><a href="index.html">Home</a><a href="list.html">All cabins</a><a href="#">Gift cards</a><a href="#">Journal</a><a href="shortlist.html">Shortlist (${saved().length})</a><a href="#">Sign in</a></div>`;
}
const picture = (hue, cls) => `<div class="${cls}" style="background:linear-gradient(160deg,hsl(${hue} 30% 72%) 0 45%,hsl(${hue+40} 28% 42%) 46% 70%,hsl(${hue+170} 30% 55%) 71%)"></div>`;
header();
// A page brought back from the back cache starts afresh, as this site's server would send it.
addEventListener("pageshow", (e) => { if (e.persisted) location.reload(); });
