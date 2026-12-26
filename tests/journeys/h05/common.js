/* global keep */
// Lessons: id, module, title, length, chapters [time, name, what is said].
const LESSONS = [
  ["l11",1,"Inside the hive","9 min",[["0:00","Welcome","A colony is one queen, some thousands of workers and, in summer, a few hundred drones."],["2:40","The frames","Brood sits in the middle, pollen around it, honey above."]]],
  ["l12",1,"Your first inspection","12 min",[["0:00","Smoke and suit","Two gentle puffs at the door, then wait a minute."],["4:10","Lifting frames","Hold frames over the box so nothing falls outside."]]],
  ["l21",2,"Reading the signs","11 min",[["0:00","Why bees swarm","Swarming is how a colony reproduces. Crowding and an ageing queen bring it on."],["3:15","How often to look","In swarm season open up every 7 days. A sealed queen cell can appear in little more than a week, so a fortnight is too long."],["6:50","Queen cells","Swarm cells usually hang along the bottom edge of the comb. A cell or two in the middle of a frame more often means the bees are replacing a failing queen."],["9:30","Keeping a record","Write down what you saw before you close up."]]],
  ["l22",2,"Splitting a colony","14 min",[["0:00","What you need","A spare brood box, a floor, a roof and frames of foundation."],["4:05","The artificial swarm","Find the old queen and put her into a new box on the original site. The flying bees return to her there, while the brood and nurse bees move a few metres away."],["10:20","A week later","Check the moved box and leave only one good cell."]]],
  ["l31",3,"Feeding in autumn","8 min",[["0:00","Syrup","Feed heavy syrup before the nights turn cold."]]],
  ["l32",3,"Winter checks","7 min",[["0:00","Weight","Heft the hive every few weeks; do not open it."]]]];
const MODULES = [[1,"Getting started"],[2,"Swarm control"],[3,"Overwintering"]];
if (!keep().attempts) keep({attempts:"none", score:"none", complete:"none", done:[], rated:"no", certificate:"no", comment:"none"});
const done = () => ["l11","l12", ...(keep().done || [])];
document.getElementById("head").innerHTML = `<div class="top"><b>Hive School</b><a href="#">Catalogue</a><a href="index.html">Course home</a><a href="#">Forum</a><a href="#">Shop</a><a href="#">Profile</a></div>`;
addEventListener("pageshow", (e) => { if (e.persisted) location.reload(); });
