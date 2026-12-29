extends SceneTree
## Donne au serveur Rust de quoi vérifier les briques : le vrai monde de Godot fait tourner des programmes tirés au hasard, et ceux des vrais
## personnages, pendant qu'il leur arrive toutes sortes de choses. Tout est noté à chaque pas (jeu/src/essais_briques.rs refait la même chose).
## Voir verifier.bat. À lancer plusieurs fois en même temps : /persos target/briques_1.json, briques_2.json... chacune ses tirages.

const BlockDefs := preload("res://scripts/core/block_defs.gd")


class Essai extends "res://scripts/rpg/monde_routes.gd":
	func _update_outdoor_mobs() -> void:
		pass


## « Aller à ma ville » : Godot lit encore la place de l'ancienne petite carte, le serveur Rust celle de la grande.
class Machine extends RpgVM:
	func _game_exec(c: Ctx, t: Dictionary, b: Dictionary, p: Dictionary) -> String:
		if b["t"] != "g_go_town" or _me(c) == null:
			return super(c, t, b, p)
		var la: Dictionary = world().map_town(str(world().chars[c.owner].get("ville_retour", "ville_1")))
		var ou := world()._center(Vector2i(int(la["x"]), int(la["y"]) + 2))
		return _do(c, t, {"k": "move", "x": ou.x, "y": ou.y}, true)


const PARTIES := 170
const PAS := 45
const N := 3
const SORTES := ["evenements", "controle", "operateurs", "variables", "console"]
## Celles que le monde ne fait qu'après le tour des joueurs : essayées dans la vie du monde (essais_briques.rs).
const APRES := ["g_goods_sell", "g_revive_ally"]
const MOTS := ["0", "1", "2", "3", "5", "10", "40", "100", "-1", "0.5", "2,5", "1e2", "abc", "", "compteur", "a", " b ", "Essai1", "essai2", "gelée", "Gelee", "x y"]
const EVENEMENTS := {"ev_attacked": true, "ev_kill": true, "ev_drop": true, "ev_spotted": true, "ev_cart_hit": true, "ev_dead": false, "ev_worn": false, "ev_level": false, "ev_full": false, "ev_revive": false, "ev_no_potion": false,
	"ev_bandits": false, "ev_cart_lost": false, "ev_quest": false, "ev_failed": false}

var w: Essai
var h := RandomNumberGenerator.new()
var blocs: Array = []
var chapeaux: Array = []
var ronds: Array = []
var hexas: Array = []
var numero := 0
var gens: Array = []
var betes: Array = []
var par_terre: Array = []
var dehors: Vector2
var objets: Dictionary
var pieces: Array
var dernier := {}
var faits := {}


func _initialize() -> void:
	w = Essai.new()
	w.vm = Machine.new(w)
	w.setup()
	for id: int in w.ents.keys():
		if w.ents[id].kind == "mob":
			w._remove(w.ents[id])
	var args := OS.get_cmdline_user_args()
	h.seed = int(args[1].get_file()) + 70
	objets = RpgData.section("objets")
	pieces = objets.keys().filter(func(k: String) -> bool: return objets[k].get("type", "") in ["arme", "armure", "bijou"])
	for t: String in BlockDefs.DEFS:
		var c: String = BlockDefs.DEFS[t]["cat"]
		if (c in SORTES or c.begins_with("g_")) and "rpg" in BlockDefs.BLOCK_MODES.get(t, ["rpg"]) and not t in APRES:
			(chapeaux if BlockDefs.is_hat(t) else blocs).append(t)
	for t: String in BlockDefs.REPORTERS:
		var d: Dictionary = BlockDefs.REPORTERS[t]
		if d["cat"] in SORTES or d["cat"].begins_with("g_"):
			(hexas if d["shape"] == "bool" else ronds).append(t)
	dehors = (w.ents[w.npc_ids["guilde_1"]] as RpgWorld.Ent).pos
	while w.in_town(dehors) or w.in_town(dehors + Vector2(700, 0)):
		dehors += Vector2(-320, 0)
	var vrais := []
	for f: String in DirAccess.get_files_at(args[0]):
		var c: Variant = JSON.parse_string(FileAccess.get_file_as_string(args[0].path_join(f)))
		if c is Dictionary and c.get("programmes") is Dictionary:
			for k: String in c["programmes"]:
				vrais.append(c["programmes"][k])
	var parties := []
	for i in PARTIES:
		numero = 0
		parties.append(_partie(i, vrais[i * 7 % vrais.size()] if i % 4 == 0 and not vrais.is_empty() else null))
	var textes := []
	for i in 1500:
		numero = 0
		var p: Variant = _abimer(_programme()) if i >= vrais.size() else vrais[i]
		p = JSON.parse_string(JSON.stringify(p, "", false, true))
		var propre := BlockDefs.sanitize(p)
		var l := []
		_dire(propre, l)
		textes.append([p, propre, l])
	var s := FileAccess.open(args[1], FileAccess.WRITE)
	s.store_string(JSON.stringify({"parties": parties, "textes": textes}, "", false, true))
	s.close()
	print("%d parties de %d pas, %d programmes nettoyés, %d vrais ; briques jamais jouées : %s" % [parties.size(), PAS, textes.size(), vrais.size(), blocs.filter(func(t: String) -> bool: return not faits.has(t))])
	quit()


func _un(l: Array) -> Variant:
	return l[h.randi_range(0, l.size() - 1)]


# ------------------------------------------------------------ des programmes au hasard

func _case(genre: String, prof: int) -> Variant:
	if genre == "cond":
		return null if h.randf() < 0.03 or prof > 4 else _valeur(_un(hexas), prof)
	if prof < 4 and h.randf() < 0.3:
		return _valeur(_un(ronds), prof)
	if not gens.is_empty() and h.randf() < 0.15:
		return str(_un(gens + betes + par_terre).id)
	return _un(MOTS)


func _valeur(t: String, prof: int) -> Dictionary:
	var n := {"t": t}
	var ks: Dictionary = BlockDefs.REPORTERS[t]["k"]
	for k: String in ks:
		match ks[k]:
			"num": n[k] = _case("", prof + 1) if h.randf() < 0.7 or not t in ["g_dist", "g_hp_of", "g_hp_pct_of", "g_lvl_of", "g_is_job", "g_cart_of", "g_attacked_id", "g_attacker_of", "g_has_buff_id"] or gens.is_empty() else str(_un(gens + betes).id)
			"bool": n[k] = _case("cond", prof + 1)
			"ch": n[k] = _un(BlockDefs.CHOICES[k])[0]
			"v": n[k] = _un(["compteur", "a", "b"])
			"l": n[k] = _un(["liste", "l2"])
			_: n[k] = BlockDefs.REP_DEFAULTS[ks[k]]
	return n


func _brique(t: String, prof: int) -> Dictionary:
	numero += 1
	var b := {"id": numero, "t": t, "p": {}}
	var p: Dictionary = BlockDefs.DEFS[t]["p"]
	for k: String in p:
		if k == "cond": b["p"][k] = _case("cond", 0)
		elif BlockDefs.CHOICES.has(k): b["p"][k] = _un(BlockDefs.CHOICES[k])[0]
		elif k == "v": b["p"][k] = _un(["compteur", "a", "b"])
		elif k == "l": b["p"][k] = _un(["liste", "l2"])
		elif k == "fn": b["p"][k] = _un(["f1", "f2", "f1", "f3"])
		elif k == "b": b["p"][k] = _un(["chasse", "Vite", "chasse", _case("", 2)])
		elif k == "id" and not gens.is_empty() and h.randf() < 0.7: b["p"][k] = str(_un(gens + betes).id)
		elif t in ["wait", "say_for"] and k == "n": b["p"][k] = _un(["0", "0.1", "0.3", "0.5"])
		elif t == "ev_hp_low" and k == "n": b["p"][k] = _un(["40", "90", "a"])
		else: b["p"][k] = _case("", 0)
	if h.randf() < 0.01:
		b["bp"] = true
	var forme := BlockDefs.shape_of(t)
	if forme in ["c", "c2"]:
		b["c"] = _suite(prof + 1)
	if forme == "c2":
		b["e"] = _suite(prof + 1)
	return b


func _suite(prof: int) -> Array:
	var l := []
	for i in h.randi_range(0 if prof > 0 else 2, 4 if prof > 0 else 8):
		var t: String = _un(blocs)
		if h.randf() < 0.35:
			t = _un(["set_var", "change_var", "print", "list_add", "call", "ret", "if", "repeat", "g_each", "for_each", "g_target_near", "g_attack", "g_has_tri", "g_use"].filter(func(x: String) -> bool: return x in blocs))
		if prof < 4 or not BlockDefs.shape_of(t) in ["c", "c2"]:
			l.append(_brique(t, prof))
	return l


func _programme() -> Array:
	var l := []
	var tetes := ["start", "start", "fn_def", "fn_def", "ev_button", "ev_hp_low", _un(chapeaux), _un(chapeaux), _un(chapeaux), _un(chapeaux)]
	for i in tetes.size():
		if i > 0 and h.randf() < 0.25:
			continue
		var tete := _brique(tetes[i], 0)
		if tetes[i] == "fn_def":
			tete["p"]["fn"] = "f%d" % (i - 1)
		l.append({"t": "stack", "id": 1000 + i, "x": 20.0, "y": 20.0 * i, "c": [tete] + _suite(0)})
	return l


## Ce qu'un programme bizarre peut contenir : le nettoyage doit rendre exactement la même chose.
func _abimer(v: Variant, prof := 0) -> Variant:
	if v is Array:
		var l: Array = v.map(func(x: Variant) -> Variant: return _abimer(x, prof + 1))
		if prof == 0 and h.randf() < 0.5:
			l.append({"t": "vars", "l": ["a", "a", " b ", "x", "3", "Énergie", "", "un nom beaucoup trop long pour tenir"], "w": ["a", "a", "l2"], "ls": ["liste", "7", "ennemis", "Alliés", "l2"], "sh": ["a", "a"] if h.randf() < 0.5 else []})
		if prof == 0 and h.randf() < 0.3:
			l.append({"t": "lvl", "cur": _un(["dev", "auto", "rien"]), "saved": {"auto": _programme().slice(0, 1), "dev": []}})
		if prof == 0 and h.randf() < 0.3:
			l.append({"t": "rep", "x": -50, "y": 9999, "id": 77, "n": _valeur(_un(ronds + hexas), 0)})
		if h.randf() < 0.02:
			l.append(_un([null, 3, "mot", [], {}, {"t": "inconnu"}, _brique("start", 3)]))
		return l
	if v is Dictionary:
		var d := {}
		for k: String in v:
			if k in ["x", "y", "id", "saved"]:   # Godot s'arrête sur une place qui n'est pas un nombre : aucun jeu n'en envoie
				d[k] = v[k]
				continue
			if h.randf() < 0.008:
				continue
			d[k] = _un([null, 3, 2.5, true, "tout", "un texte vraiment très long qui dépasse toutes les limites prévues pour une case", {"t": "add"} if k in ["n", "a", "b", "x", "y"] else 7]) if h.randf() < 0.01 else _abimer(v[k], prof + 1)
		return d
	return v


func _dire(v: Variant, l: Array) -> void:
	if v is Array:
		for x: Variant in v:
			_dire(x, l)
	elif v is Dictionary:
		if v.get("p") is Dictionary and v.has("t"):
			l.append(BlockDefs.block_text(v))
		for k: String in ["c", "e", "saved", "auto", "dev"]:
			if v.has(k):
				_dire(v[k], l)


# ------------------------------------------------------------ une partie

func _partie(i: int, vrai: Variant) -> Dictionary:
	for e: RpgWorld.Ent in gens:
		w.leave(e.cid)
	for id: int in w.ents.keys():
		if w.ents[id].kind in ["mob", "drop"]:
			w._remove(w.ents[id])
	gens = []
	betes = []
	par_terre = []
	dernier = {}
	w.time = float(i * 1000)
	var pnj: String = _un(w.npc_ids.keys())
	var ici: Vector2 = dehors if h.randf() < 0.55 else (w.ents[w.npc_ids[pnj]] as RpgWorld.Ent).pos + Vector2(0, 40)
	var persos := []
	for q in N:
		var c := _perso(i, q, ici)
		w.join(c)
		var e := w.pc(str(c["id"]))
		gens.append(e)
		e.hp = e.hp_max * h.randf_range(0.2, 1.0) if h.randf() < 0.5 else e.hp_max
		e.mp = e.mp_max * h.randf()
		persos.append({"perso": null, "id": e.id, "pet": e.pet, "cart": e.cart, "vie": e.hp, "mana": e.mp})
	var moi: RpgWorld.Ent = gens[0]
	var groupe := h.randf() < 0.6
	if groupe:
		for q in range(1, N):
			w.command(moi.cid, {"k": "party_invite", "t": gens[q].id})
			w.command(gens[q].cid, {"k": "party_accept"})
	var especes := RpgData.section("monstres").keys()
	var l := []
	for q in h.randi_range(0, 7):
		var type: String = _un(especes)
		var d := RpgData.monster(type)
		var m := w._new_ent("mob", type, ici + Vector2.from_angle(h.randf() * TAU) * h.randf_range(20, 1000))
		m.name = str(d["label"])
		m.level = int(d["niveau"])
		m.hp_max = 100.0
		m.hp = float(h.randi_range(1, 100))
		m.dead = h.randf() < 0.1
		m.bandit_of = moi.cart if h.randf() < 0.2 and moi.cart != 0 else 0
		betes.append(m)
		l.append([m.id, type, m.pos.x, m.pos.y, m.hp, m.dead, m.bandit_of])
	var chutes := []
	for q in h.randi_range(0, 4):
		var it := _objet({"uid": 0})
		it["uid"] = 0
		var d := w._new_ent("drop", str(it["id"]), ici + Vector2.from_angle(h.randf() * TAU) * h.randf_range(10, 500))
		d.item = it.duplicate(true)
		d.ne = w.time
		d.prio = _un(["", moi.cid, gens[1].cid])
		d.prio_t = w.time + RpgData.num("butin", "priorite", 15.0)
		d.expire = w.time + 100000.0
		par_terre.append(d)
		chutes.append([d.id, it, d.prio, d.pos.x, d.pos.y])
	# Le programme connaît déjà les numéros de ceux qui sont là.
	var prog: Array = vrai if vrai != null else BlockDefs.sanitize(_programme())
	w.chars[moi.cid]["programmes"] = {"principal": prog}
	for q in N:
		persos[q]["perso"] = w.chars[gens[q].cid].duplicate(true)
		w.logs[gens[q].cid].clear()
	w.vm.load_program(moi.cid)
	var pas := [{"temps": w.time, "suivant": w.next_id, "f": _fiche(moi)}]
	for q in PAS:
		var graine := h.randi() % 1000000000
		w.rng.seed = graine
		var g := _geste(moi, ici)
		var dt: float = 0.1 if h.randf() < 0.85 else _un([0.5, 1.0, 5.0, 70.0])
		dt *= 1.0003   # jamais pile à la fin d'une attente : les arrondis des deux serveurs ne sont pas les mêmes
		w.time += dt
		moi.potion_cd = maxf(0.0, moi.potion_cd - dt)
		for e: RpgWorld.Ent in gens:
			for k: String in e.buffs.keys():
				if w.time >= float(e.buffs[k][1]) - 0.00001:
					e.buffs.erase(k)
		var suivant := w.next_id
		w.vm.tick()
		if moi.pet != 0 and not w.ents.has(moi.pet):
			moi.pet = 0
		pas.append({"g": g, "temps": w.time, "suivant": suivant, "graine": graine, "f": _fiche(moi)})
	_compter(prog)
	return {"persos": persos, "groupe": groupe, "monstres": l, "chutes": chutes, "pas": pas, "debut": float(i * 1000)}


func _compter(v: Variant) -> void:
	if v is Array:
		for x: Variant in v:
			_compter(x)
	elif v is Dictionary:
		if v.has("p"):
			faits[v["t"]] = true
		_compter(v.get("c"))
		_compter(v.get("e"))


func _objet(c: Dictionary) -> Dictionary:
	var id: String = _un(BlockDefs.CHOICES["ob"])[0] if h.randf() < 0.4 else (_un(pieces) if h.randf() < 0.6 else _un(objets.keys()))
	if not objets.has(id):
		id = "potion_vie_1"
	c["uid"] = int(c["uid"]) + 1
	var piece := id in pieces
	var it := {"id": id, "q": h.randi_range(1, RpgData.stack_max(id)), "plus": h.randi_range(0, 7) if piece and h.randf() < 0.5 else 0, "rar": h.randi_range(0, 3) if piece and h.randf() < 0.4 else 0, "uid": int(c["uid"]) - 1}
	if piece:
		it["dur"] = float(objets[id].get("durabilite", 0)) * _un([1.0, 0.5, 0.02])
		if h.randf() < 0.5:
			RpgWorld.roll_options(it, h.randi_range(0, 4), h)
	return it


func _perso(i: int, q: int, ici: Vector2) -> Dictionary:
	var c: Dictionary = RpgWorld.new_character("b%d_%d" % [i, q], "essai", "Essai%d" % q, "#4fc3f7", {})
	var m: String = _un(["marchand", "voleur", "chasseur", ""])
	c.merge({"niveau": h.randi_range(1, 100), "sp": h.randi_range(0, 3000), "points": h.randi_range(0, 9), "str": h.randi_range(20, 200), "int": h.randi_range(20, 200), "objets_v": 2, "briques": true, "carte": "grandes_routes", "or": _un([0, 500, 900000]),
		"pos": [ici.x + q * 12.0, ici.y], "metier": m, "metiers": {m: h.randi_range(0, 400000)} if m != "" else {}, "tenue": m != "" and h.randf() < 0.6, "prog_on": false}, true)
	for k in RpgWorld.bag_places():
		c["inv"][k] = _objet(c) if h.randf() < 0.5 else null
	var arme := _objet(c)
	arme.merge({"id": _un(["epee_1", "arc_1", "baton_1"].filter(func(x: String) -> bool: return objets.has(x))), "q": 1, "plus": 0, "rar": 0, "dur": 40.0}, true)
	arme.erase("opt")
	c["eq"]["arme"] = arme
	var skills := RpgData.section("competences")
	for a: String in RpgData.section("maitrises"):
		if h.randf() < 0.7:
			c["maitrises"][a] = h.randi_range(1, int(c["niveau"]))
	for s: String in skills:
		if h.randf() < 0.5:
			c["competences"][s] = 1
	if h.randf() < 0.6:
		c["familier"] = _un(RpgData.section("familiers").keys())
		c["fam_garde"] = h.randf() < 0.5
		c["fam_sac"] = range(32).map(func(_k: int) -> Variant: return _objet(c) if h.randf() < 0.4 else null)
	if h.randf() < 0.5:
		c["transport"] = {"type": _un(RpgData.section("transports").keys()), "vie": 0.0}
	return c


# ------------------------------------------------------------ ce qui lui arrive entre deux pas

func _geste(moi: RpgWorld.Ent, ici: Vector2) -> Array:
	var x := h.randf()
	var qui: RpgWorld.Ent = _un(gens)
	if x < 0.28:
		return []
	if x < 0.5:   # il a fini ce qu'il faisait
		moi.task = {"k": "idle"}
		moi.path = []
		moi.retour = 0.0
		return ["fini"]
	if x < 0.56:
		moi.pos = ici + Vector2.from_angle(h.randf() * TAU) * h.randf_range(0, 400) if h.randf() < 0.8 else (w.ents[w.npc_ids[_un(w.npc_ids.keys())]] as RpgWorld.Ent).pos + Vector2(0, 40)
		w._regrid(moi)
		return ["place", moi.pos.x, moi.pos.y]
	if x < 0.62:
		qui.hp = maxf(1.0, qui.hp_max * _un([0.05, 0.3, 0.6, 1.0]))
		qui.mp = qui.mp_max * _un([0.05, 0.3, 0.6, 1.0])
		return ["vie", gens.find(qui), qui.hp, qui.mp]
	if x < 0.76:
		var ev: String = _un(EVENEMENTS.keys())
		var de: RpgWorld.Ent = _un(gens + betes)
		w.vm.fire(moi, ev, {"id": de.id} if EVENEMENTS[ev] else {})
		return ["signal", ev, de.id if EVENEMENTS[ev] else 0]
	if x < 0.82:
		var o: Dictionary = {"k": "button", "b": _un(["chasse", "VITE", " chasse", "autre"])}
		if h.randf() < 0.5:
			o = _un([{"k": "move", "x": moi.pos.x + 50.0, "y": moi.pos.y}, {"k": "stop"}, {"k": "attack", "t": _un(gens + betes).id}, {"k": "talk", "npc": _un(w.npc_ids.keys())}, {"k": "pickup", "t": _un(par_terre).id if not par_terre.is_empty() else 5}, {"k": "cart_ride", "on": h.randf() < 0.5}])
		w.command(moi.cid, o.duplicate())
		return ["ordre", o]
	if x < 0.85:
		var o: Dictionary = _un([{"k": "debug", "op": "pause"}, {"k": "debug", "op": "step"}, {"k": "debug", "op": "resume"}, {"k": "debug", "op": "resume"}, {"k": "prog_run", "on": true}, {"k": "prog_run", "on": h.randf() < 0.6}])
		w.command(moi.cid, o.duplicate())
		return ["ordre", o]
	if x < 0.87:
		moi.dead = not moi.dead
		moi.hp = 0.0 if moi.dead else moi.hp_max
		if moi.dead:
			moi.task = {"k": "idle"}
		return ["ko", moi.dead]
	if x < 0.88:
		w.vm.debug.erase(moi.cid)
		w.command(moi.cid, {"k": "debug", "op": "resume"})
		return ["ordre", {"k": "debug", "op": "resume"}]
	if x < 0.93:
		var de: RpgWorld.Ent = _un(gens + betes)
		var sur: RpgWorld.Ent = w.ents[qui.cart] if w.ents.has(qui.cart) and h.randf() < 0.3 else qui
		sur.hit_by[de.id] = w.time
		if sur == moi:
			w.attacked_at[moi.cid] = w.time
			moi.fight_t = w.time
		return ["coup", gens.find(qui), sur != qui, de.id]
	if x < 0.97:
		var k: String = _un(BlockDefs.CHOICES["bf"] + BlockDefs.CHOICES["ms"].filter(func(c: Array) -> bool: return c[0] != "tous"))[0]
		var v := h.randf_range(-0.5, 0.5)
		qui.buffs[k] = [v, w.time + 20.0]
		return ["etat", gens.find(qui), k, v]
	if not betes.is_empty():
		var m: RpgWorld.Ent = _un(betes)
		m.dead = true
		return ["mort", m.id]
	return []


func _fiche(e: RpgWorld.Ent) -> Variant:
	var cid := e.cid
	var c: Dictionary = w.chars[cid]
	var sac := func(l: Array) -> String: return "".join(l.map(func(o: Variant) -> String: return "- " if o == null else "%s.%d.%d " % [o["id"], int(o["q"]), int(o["uid"])]))
	var but := [str(e.task.get("k", "idle")), int(e.task.get("t", 0))]
	if but[0] == "talk":
		but[1] = w.ents[but[1]].type
	elif but[0] == "move":
		but[1] = [snappedf(e.task["p"].x, 0.01), snappedf(e.task["p"].y, 0.01)]
	elif but[0] == "skill":
		but.append(str(e.task.get("s", "")))
	elif but[0] == "ride":
		but[1] = 0
	var bilan: Dictionary = w.bilans.get(cid, {}).duplicate()
	bilan.erase("t0")
	var f := {"dits": w.logs.get(cid, []).map(func(l: Array) -> Array: return [l[1], l[2]]), "but": but, "prog": str(e.task.get("src", "")) == "prog" if but[0] != "idle" else false, "boutons": w.vm.buttons.get(cid, []), "tri": w.pet_tri.get(cid, []), "bilan": bilan,
		"dbg": w.vm.info(w.vm.ctxs[cid]) if w.vm.ctxs.has(cid) else null, "pas": w.vm.debug.get(cid, {}), "sac": sac.call(c["inv"]), "fam": sac.call(w.pet_bag(cid)) if c.has("familier") and str(c["familier"]) != "" else "", "eq": c["eq"].values().map(func(o: Dictionary) -> int: return int(o["uid"])),
		"nombres": [c["or"], c["sp"], c["points"], c["str"], c["int"], snappedf(e.hp, 0.001), snappedf(e.mp, 0.001), e.retour, e.depart], "memoire": c.get("memoire", {}), "dit": e.say, "garde": bool(c.get("fam_garde", false)), "familier": str(c.get("familier", "")),
		"tenue": w.suited(e), "convoi": w.ents.has(e.cart), "savoir": [c["maitrises"], c["competences"]], "sol": w.ents.values().filter(func(o: RpgWorld.Ent) -> bool: return o.kind == "drop").size()}.duplicate(true)
	if f["dbg"] != null:
		f["dbg"].erase("key")
	w.logs[cid].clear()
	# Seulement ce qui a changé.
	var out := {}
	for k: String in f:
		var t := JSON.stringify(f[k], "", false, true)
		if dernier.get(k, "") != t:
			dernier[k] = t
			out[k] = f[k]
	return out
