extends SceneTree
## Donne au serveur Rust de quoi vérifier les objets : le vrai monde de Godot tire des butins et joue des ordres au hasard (sac, équipement,
## marchands, alchimie, coffre), et tout est noté (jeu/src/essais_objets.rs refait la même chose). Voir verifier.bat.
## Deux moitiés, à lancer en même temps : target/butins.json et target/ordres.json, selon le nom du fichier donné.


class Essai extends "res://scripts/rpg/monde_routes.gd":
	func _update_outdoor_mobs() -> void:
		pass


const ORDRES := ["inv_move", "inv_move", "inv_move", "inv_split", "inv_split", "equip", "equip", "equip", "unequip", "unequip", "use", "throw", "buy", "buy", "buy", "sell", "sell", "repair", "enhance", "enhance", "enhance", "enhance",
	"imbue", "imbue", "imbue", "_lire", "_lire", "_lire", "corps", "vue_3d", "break", "stock_put", "stock_put", "stock_put", "stock_take", "stock_take", "stock_move", "stock_vers", "stock_page", "_ramasser", "_ramasser", "_user"]

var w: Essai
var h := RandomNumberGenerator.new()
var objets: Dictionary
var pieces: Array
var piles: Array
var numero := 0


func _initialize() -> void:
	w = Essai.new()
	w.vm = RpgVM.new(w)
	w.setup()
	h.seed = 41
	objets = RpgData.section("objets")
	pieces = objets.keys().filter(func(k: String) -> bool: return objets[k].get("type", "") in ["arme", "armure", "bijou"])
	piles = objets.keys().filter(func(k: String) -> bool: return not k in pieces and not objets[k].get("type", "") in ["marchandise", "monture", "transport", "familier", "parchemin", "potion"])
	for id: int in w.ents.keys():
		if w.ents[id].kind == "mob":
			w._remove(w.ents[id])
	var fichier: String = OS.get_cmdline_user_args()[0]
	var out := {"butins": _butins(), "voisins": _voisins()} if fichier.ends_with("butins.json") else {"ordres": _ordres()}
	var s := FileAccess.open(fichier, FileAccess.WRITE)
	s.store_string(JSON.stringify(out, "", false, true))   # l'ordre des options compte
	s.close()
	for k: String in out:
		print("%s : %d" % [k, out[k].size()])
	quit()


func _par_terre() -> Array:
	var l := []
	for id: int in w.ents.keys():
		var e: RpgWorld.Ent = w.ents[id]
		if e.kind == "drop":
			l.append([e.item.duplicate(true), e.pos.x, e.pos.y, e.prio])
			w._remove(e)
	return l


## Ce que laissent des monstres vaincus, un peu partout. On garde les premiers, puis seulement ceux qui ont laissé un sceau.
func _butins() -> Array:
	var especes := RpgData.section("monstres").keys()
	var l := []
	for i in 60000:
		var type: String = especes[h.randi_range(0, especes.size() - 1)]
		var m := w._new_ent("mob", type, w._center(Vector2i(h.randi_range(10, w.w - 10), h.randi_range(10, w.h - 10))))
		m.level = int(RpgData.monster(type)["niveau"])
		m.variant = "unique" if RpgData.monster(type).get("unique", false) else ["normal", "champion", "geant"][h.randi_range(0, 2)]
		w.rng.seed = i + 1
		w._loot(m)
		var chutes := _par_terre()
		if i < 2500 or chutes.any(func(x: Array) -> bool: return int(x[0].get("rar", 0)) > 0):
			l.append({"graine": i + 1, "type": type, "variante": m.variant, "pos": [m.pos.x, m.pos.y], "chutes": chutes})
		w._remove(m)
	return l


## À qui peut-on parler d'ici ?
func _voisins() -> Array:
	var e := _perso()
	var l := []
	for id: String in w.npc_ids:
		var n: RpgWorld.Ent = w.ents[w.npc_ids[id]]
		for i in 12:
			e.pos = n.pos + Vector2.from_angle(h.randf() * TAU) * h.randf_range(5, 180)
			l.append([id, e.pos.x, e.pos.y, w.near_npc(e, "vend") != null, w.near_npc(e, "repare") != null, w.near_npc(e, "stockage") != null, w._npc_reachable(e, n)])
	w.leave(e.cid)
	return l


func _piece(rar: int) -> Dictionary:
	var it := {"id": pieces[h.randi_range(0, pieces.size() - 1)], "q": 1, "plus": h.randi_range(0, 10) if h.randf() < 0.7 else 0, "rar": rar}
	if h.randf() < 0.8:
		RpgWorld.roll_options(it, h.randi_range(0, 6), h)
	if h.randf() < 0.7:
		it["bs"] = RpgWorld.roll_base(RpgData.item(it["id"]), rar, h)
	if h.randf() < 0.2:
		it["abime"] = 10 * h.randi_range(1, 7)
	if objets[it["id"]].has("durabilite"):
		it["dur"] = [0.0, 0.02, 10.01, RpgWorld.max_dur(it), RpgWorld.max_dur(it) * h.randf()][h.randi_range(0, 4)]
	return it


func _pile() -> Dictionary:
	var id: String = piles[h.randi_range(0, piles.size() - 1)]
	var mx := RpgData.stack_max(id)
	return {"id": id, "q": [1, mx, h.randi_range(1, mx), mini(mx, h.randi_range(1, 12))][h.randi_range(0, 3)], "plus": 0, "rar": 0}


func _objet(c: Dictionary) -> Dictionary:
	var it := _piece(h.randi_range(0, 3)) if h.randf() < 0.5 else _pile()
	it["uid"] = int(c["uid"])
	c["uid"] = int(c["uid"]) + 1
	return it


const A_LA_MAIN := ["parchemin_competence", "parchemin_force", "parchemin_intelligence", "parchemin_apparence", "parchemin_apparence_offert"]


## Des parchemins à lire à la main, des compétences à oublier, et une barre à lui ou celle de départ, l'ancienne ou la nouvelle.
func _a_refaire(c: Dictionary) -> void:
	c.merge({"sp": h.randi_range(0, 500), "points": h.randi_range(0, 60), "xp": h.randi_range(0, 1)}, true)
	if h.randf() < 0.1:
		c["niveau"] = 1
	if h.randf() < 0.2:
		c["str"] = 10
	if h.randf() < 0.5:
		c["corps"] = {"macros": {"age": 0.5}, "reglages": {}, "visage": 0.0}
	if h.randf() < 0.5:
		c.erase("barre_v")
	var toutes := RpgData.section("competences").keys()
	for i in h.randi_range(0, 12):
		var sid: String = toutes[h.randi_range(0, toutes.size() - 1)]
		c["competences"][sid] = h.randi_range(1, int(RpgData.skill(sid).get("rangs", 1)))
	if h.randf() < 0.5 and not c["competences"].is_empty():
		var l := []
		for i in RpgWorld.HOTBAR_SIZE:
			l.append([{}, {"t": "item", "id": "potion_vie_1"}, {"t": "skill", "id": c["competences"].keys()[h.randi_range(0, c["competences"].size() - 1)]}][h.randi_range(0, 2)])
		c["barre"] = l
	for id: String in A_LA_MAIN:
		if h.randf() < 0.7:
			c["inv"][h.randi_range(0, RpgWorld.bag_places() - 1)] = {"id": id, "q": h.randi_range(1, RpgData.stack_max(id)), "plus": 0, "rar": 0, "uid": int(c["uid"])}
			c["uid"] = int(c["uid"]) + 1


## Un personnage avec un sac, un équipement et un coffre au hasard ; parfois tout est plein.
func _perso() -> RpgWorld.Ent:
	numero += 1
	var c: Dictionary = RpgWorld.new_character("o%d" % numero, "essai", "Essai%d" % numero, "#4fc3f7", {})
	c.merge({"niveau": h.randi_range(1, 100), "str": h.randi_range(10, 200), "int": h.randi_range(10, 200), "objets_v": 2, "briques": true, "carte": "grandes_routes", "pos": [16000.0, 16000.0],
		"or": [0, 500, 1000000, 100000000][h.randi_range(0, 3)]}, true)
	var plein := h.randf() < 0.25
	for i in RpgWorld.bag_places():
		c["inv"][i] = _objet(c) if plein or h.randf() < 0.6 else null
	_a_refaire(c)
	for k in RpgWorld.POCHE.size():
		c["inv"][RpgWorld.bag_places() + k] = {"id": RpgWorld.POCHE[k], "q": h.randi_range(1, 60), "plus": 0, "rar": 0, "uid": 5000 + k} if h.randf() < 0.8 else null
	for p in 3:
		var page: Array = c["stock"]
		if p > 0:
			if not c.has("stock_pages"):
				c["stock_pages"] = [[], []]
			page = c["stock_pages"][p - 1]
		for i in ([200, 199, h.randi_range(0, 30)][h.randi_range(0, 2)] if plein else h.randi_range(0, 12)):
			page.append(_objet(c))
	for i in 25:
		var it := _objet(c)
		var d := RpgData.item(it["id"])
		var place: String = "arme" if d["type"] == "arme" else str(d.get("slot", ""))
		if place == "anneau":
			place = "anneau1" if h.randf() < 0.5 else "anneau2"
		if d["type"] in ["arme", "armure", "bijou"] and not c["eq"].has(place) and not (place == "secondaire" and c["eq"].has("arme")):
			c["eq"][place] = it
	w.join(c)
	return w.pc(str(c["id"]))


## Une case du sac, plutôt pleine et du genre voulu quand c'est possible ; parfois n'importe quoi.
func _case(l: Array, genres := []) -> int:
	if h.randf() < 0.06:
		return [-1, l.size(), 999][h.randi_range(0, 2)]
	if h.randf() < 0.85:
		var bonnes := range(l.size()).filter(func(i: int) -> bool: return l[i] != null and (genres.is_empty() or RpgData.item(str(l[i]["id"])).get("type", "") in genres))
		if not bonnes.is_empty():
			return bonnes[h.randi_range(0, bonnes.size() - 1)]
	return h.randi_range(0, maxi(l.size() - 1, 0))


func _un_ordre(e: RpgWorld.Ent, k: String) -> Dictionary:
	var c: Dictionary = w.chars[e.cid]
	var inv: Array = c["inv"]
	var page := h.randi_range(0, 2)
	var st: Array = w.stock_page(e.cid, page)
	var equipables := ["arme", "armure", "bijou"]
	match k:
		"inv_move":
			var a := _case(inv)
			var b := _case(inv)
			if h.randf() < 0.4 and a >= 0 and a < inv.size() and inv[a] != null:   # une pile du même objet
				for j in inv.size():
					if j != a and inv[j] != null and inv[j]["id"] == inv[a]["id"]:
						b = j
			return {"a": a, "b": b}
		"inv_split":
			var a := _case(inv, ["butin", "elixir", "tablette", "element", "poudre", "pilule"])
			return {"i": a, "n": h.randi_range(0, 8) if h.randf() < 0.6 else h.randi_range(0, 300)}
		"equip", "use":
			var places: Array = RpgData.rules()["emplacements"]
			var i := _case(inv, equipables)
			if k == "use" and i >= 0 and i < inv.size() and inv[i] != null and RpgData.item(str(inv[i]["id"])).get("type", "") in ["parchemin", "monture", "transport", "familier"]:
				i = -1   # les voyages, les montures et les familiers viendront plus tard
			return {"i": i, "slot": places[h.randi_range(0, places.size() - 1)] if h.randf() < 0.4 else ""}
		"_lire":
			var l := range(inv.size()).filter(func(i: int) -> bool: return inv[i] != null and str(inv[i]["id"]) in A_LA_MAIN)
			var sus: Array = c["competences"].keys() if h.randf() < 0.9 else RpgData.section("competences").keys()
			return {"i": -1 if l.is_empty() else l[h.randi_range(0, l.size() - 1)], "s": "" if sus.is_empty() or h.randf() < 0.1 else sus[h.randi_range(0, sus.size() - 1)]}
		"corps":
			return {"corps": {"macros": {"age": h.randf()}, "reglages": {}, "visage": h.randf()} if h.randf() < 0.9 else 3}
		"unequip":
			var places: Array = RpgData.rules()["emplacements"]
			return {"slot": places[h.randi_range(0, places.size() - 1)], "to": -1 if h.randf() < 0.5 else _case(inv, equipables if h.randf() < 0.6 else [])}
		"throw", "break":
			return {"i": _case(inv, equipables + ["butin"] if k == "break" else [])}
		"sell":
			return {"i": _case(inv), "n": h.randi_range(-1, 6)}
		"buy":
			var n := w.near_npc(e, "vend")
			var l: Array = RpgData.npc(n.type)["vend"] if n != null and h.randf() < 0.9 else objets.keys()
			return {"it": l[h.randi_range(0, l.size() - 1)], "n": [1, 3, 40, 999][h.randi_range(0, 3)]}
		"enhance", "imbue":
			var x := _case(inv, ["elixir"] if k == "enhance" else ["tablette"])
			var i := _case(inv, equipables)
			if h.randf() < 0.9 and x >= 0 and x < inv.size() and inv[x] != null:   # un objet qui va avec
				var d := RpgData.item(str(inv[x]["id"]))
				for j in inv.size():
					if inv[j] == null:
						continue
					var dj := RpgData.item(str(inv[j]["id"]))
					if (d.get("type", "") == "elixir" and dj.get("type", "") == d["pour"] and int(dj["degre"]) <= int(d["degre"])) \
							or (d.get("type", "") == "tablette" and d["option"] in RpgWorld.options_for(dj)):
						i = j
			return {"i": i, "x": x}
		"stock_put":
			return {"i": _case(inv), "p": page}
		"stock_take":
			return {"i": _case(st), "p": page}
		"stock_move":
			return {"a": _case(st), "b": _case(st), "p": page}
		"stock_vers":
			return {"a": _case(st), "p": page, "vers": h.randi_range(-1, 3)}
		"stock_page":
			return {"p": h.randi_range(-1, 4)}
		"_ramasser":
			var it := _piece(h.randi_range(0, 3)) if h.randf() < 0.4 else (_pile() if h.randf() < 0.8 else {"id": "or", "q": h.randi_range(1, 900)})
			if h.randf() < 0.2:
				it = {"id": "epee_1", "q": 1, "plus": 0, "rar": 0, "dur": 70.0, "uid": 3}
			return {"objet": it, "pour": ["", e.cid, "p777"][h.randi_range(0, 2)]}
		"_user":
			var l: Array = c["eq"].keys()
			return {"piece": "" if l.is_empty() else l[h.randi_range(0, l.size() - 1)], "x": [0.03, 0.05, 1.0, 300.0][h.randi_range(0, 3)]}
	return {}


func _ordres() -> Array:
	var marchands := RpgData.section("pnj").keys().filter(func(id: String) -> bool: return RpgData.npc(id).has("vend"))
	var forgerons := RpgData.section("pnj").keys().filter(func(id: String) -> bool: return RpgData.npc(id).get("repare", false))
	var gardiens := RpgData.section("pnj").keys().filter(func(id: String) -> bool: return RpgData.npc(id).get("stockage", false))
	var tous := []
	for i in 400:
		var e := _perso()
		var c: Dictionary = w.chars[e.cid]
		var cas := {"perso": c.duplicate(true), "ordres": []}
		for n in 150:
			var k: String = ORDRES[h.randi_range(0, ORDRES.size() - 1)]
			var ou: Array = gardiens if k.begins_with("stock") else (forgerons if k == "repair" else marchands)
			var pnj: RpgWorld.Ent = w.ents[w.npc_ids[ou[h.randi_range(0, ou.size() - 1)]]]
			e.pos = pnj.pos + Vector2(h.randf_range(-20, 20), h.randf_range(-20, 20)) if h.randf() < 0.96 else pnj.pos + Vector2(400, 0)
			var o := _un_ordre(e, k)
			o["k"] = "use" if k == "_lire" else k
			w.fx = []
			w.logs[e.cid] = []
			var graine := i * 1000 + n + 1
			w.rng.seed = graine
			var note := o.duplicate(true)
			match k:
				"_ramasser":
					var d := w._new_ent("drop", str(o["objet"]["id"]), e.pos)
					d.item = o["objet"]
					d.prio = o["pour"]
					d.prio_t = w.time + 15.0
					var non: String = w._pickup(e, d)
					if non != "":
						w.tell(e, non, "warn")
				"_user":
					if o["piece"] != "":
						w._wear(e, o["piece"], o["x"])
				_:
					w.command(e.cid, o)
			cas["ordres"].append([note, graine, e.pos.x, e.pos.y, w.logs[e.cid].map(func(x: Array) -> Array: return [x[1], x[2]]),
				w.fx.map(func(f: Dictionary) -> Array: return [f["txt"], f["k"], f["x"], f["y"], ""]), _par_terre(), _signe(c), [c["or"], c["uid"], e.hp_max, e.st["phys"], e.st["def_phys"], w.arme_cassee(e), w.repair_cost(e.cid)],
				[c["sp"], c["points"], c["str"], c["int"], c["competences"].duplicate(), RpgWorld.hotbar_of(c).duplicate(true), c.get("corps", {}).duplicate(true)]])
		cas["apres"] = c.duplicate(true)
		tous.append(cas)
		w.leave(e.cid)
	return tous


## Où est chaque objet, en une ligne : pour trouver le premier ordre qui ne fait pas pareil.
func _signe(c: Dictionary) -> String:
	var t := ""
	for l: Array in [c["inv"], c["stock"]] + c.get("stock_pages", []):
		for o in l:
			t += "-" if o == null else "%s.%d.%d.%d " % [o["id"], o["q"], o.get("plus", 0), o.get("uid", 0)]
		t += "|"
	var places: Array = c["eq"].keys()
	places.sort()
	for s: String in places:
		t += "%s.%s.%d.%d " % [s, c["eq"][s]["id"], c["eq"][s].get("plus", 0), c["eq"][s].get("uid", 0)]
	return t.md5_text().left(8)
