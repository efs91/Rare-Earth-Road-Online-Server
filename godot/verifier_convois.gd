extends SceneTree
## Donne au serveur Rust de quoi vérifier les métiers, les convois, les chevaux, les familiers et les voyages : le vrai monde de Godot joue
## des ordres au hasard entre six joueurs, et tout est noté (jeu/src/essais_convois.rs refait la même chose).
## Voir verifier.bat. À lancer plusieurs fois en même temps : target/convois_1.json, convois_2.json... chacune ses tirages.


class Essai extends "res://scripts/rpg/monde_routes.gd":
	func _update_outdoor_mobs() -> void:
		pass
	func _wear(e: Ent, slot: String, amount: float) -> void:   # le tirage de la pièce usée, comme le serveur Rust
		var l: Array = chars[e.cid]["eq"].keys()
		if slot == "" and not l.is_empty():
			slot = l[mini(int(rng.randf() * l.size()), l.size() - 1)]
		if slot != "":
			super(e, slot, amount)


const N := 6
## Chaque ordre, et combien de fois il est tiré.
const ORDRES := {"job_set": 5, "job_suit": 9, "cart_buy": 5, "cart_dismiss": 4, "cart_ride": 4, "horse_buy": 4, "horse_ride": 6, "goods_buy": 14, "goods_sell": 14, "use": 18, "pet_put": 8, "pet_take": 7, "pet_move": 5, "pet_split": 4, "pet_garde": 3,
	"travel": 6, "retour_stop": 1, "attack": 8, "_coup": 16, "_caisses": 9, "_ramasser": 5, "_attendre": 14, "_bandits": 5, "_ko": 5, "_don": 5, "_oublier": 1, "_depart": 3, "_blesser": 3}

var w: Essai
var h := RandomNumberGenerator.new()
var tirage: Array = []
var ids: Array = []
var dernier := {}
var utiles: Array
var caisses: Array
var villes: Array
var dehors: Vector2


func _initialize() -> void:
	w = Essai.new()
	w.vm = null
	w.setup()
	for id: int in w.ents.keys():
		if w.ents[id].kind == "mob":
			w._remove(w.ents[id])
	var fichier: String = OS.get_cmdline_user_args()[0]
	h.seed = int(fichier.get_file()) + 900
	for k: String in ORDRES:
		for i in ORDRES[k]:
			tirage.append(k)
	var objets := RpgData.section("objets")
	utiles = objets.keys().filter(func(k: String) -> bool: return objets[k].get("type", "") in ["monture", "transport", "familier", "parchemin"])
	caisses = objets.keys().filter(func(k: String) -> bool: return objets[k].get("type", "") == "marchandise")
	villes = RpgData.section("villes").keys()
	dehors = (w.ents[w.npc_ids["guilde_1"]] as RpgWorld.Ent).pos
	while w.in_town(dehors) or w.in_town(dehors + Vector2(300, 300)):
		dehors += Vector2(-320, 0)
	var debut := []
	for i in N:
		var c: Dictionary = RpgWorld.new_character("g%d" % i, "essai", "Essai%d" % i, "#4fc3f7", {})
		var ici: Vector2 = (w.ents[w.npc_ids["comptoir_1"]] as RpgWorld.Ent).pos
		var m: String = ["marchand", "voleur", "chasseur", "marchand", "voleur", ""][i]
		c.merge({"niveau": [60, 55, 62, 30, 90, 40][i] + h.randi_range(-3, 3), "str": h.randi_range(50, 300), "int": h.randi_range(50, 300), "objets_v": 2, "briques": true, "carte": "grandes_routes", "pos": [ici.x, ici.y], "or": h.randi_range(0, 900000),
			"metier": m, "metiers": {m: h.randi_range(0, 4000000)} if m != "" else {}, "tenue": h.randf() < 0.7 and m != ""}, true)
		for k in RpgWorld.bag_places():
			c["inv"][k] = _objet(c) if h.randf() < [0.3, 0.8, 0.5][i % 3] else null
		if i % 2 == 0:
			c["eq"]["arme"] = _piece(c, "epee_2")
			c["eq"]["plastron"] = _piece(c, "plastron_lourd_2")
		w.join(c)
		ids.append(str(c["id"]))
		w.logs[ids[i]].clear()
		debut.append(c.duplicate(true))
	var ordres := []
	for i in 2600:
		w.time += 0.1 if h.randf() < 0.3 else h.randf_range(0.5, 7.0)
		ordres.append(_ordre())
	var s := FileAccess.open(fichier, FileAccess.WRITE)
	s.store_string(JSON.stringify({"persos": debut, "ordres": ordres}, "", false, true))
	s.close()
	var faits := {}
	for o: Dictionary in ordres:
		faits[o["o"]["k"]] = int(faits.get(o["o"]["k"], 0)) + (1 if o["bien"] else 0)
	print("%d ordres, réussis : %s" % [ordres.size(), faits])
	quit()


func _objet(c: Dictionary) -> Dictionary:
	var id: String = _un(utiles) if h.randf() < 0.6 else _un(["gelee", "elem_feu", "potion_vie_1", "epee_1"])
	c["uid"] = int(c["uid"]) + 1
	return {"id": id, "q": h.randi_range(1, RpgData.stack_max(id)), "plus": 0, "rar": 0, "uid": int(c["uid"]) - 1}


func _piece(c: Dictionary, id: String) -> Dictionary:
	c["uid"] = int(c["uid"]) + 1
	return {"id": id, "q": 1, "plus": 0, "rar": 0, "uid": int(c["uid"]) - 1, "dur": 60.0}


func _un(l: Array) -> Variant:
	return l[h.randi_range(0, l.size() - 1)]


func _pnj(id: String) -> Vector2:
	return (w.ents[w.npc_ids[id]] as RpgWorld.Ent).pos


func _aller(e: RpgWorld.Ent, p: Vector2, loin := 70.0) -> void:
	e.pos = p + Vector2.from_angle(h.randf() * TAU) * h.randf() * loin
	w._regrid(e)


func _case(l: Array, quoi := "") -> int:
	var bonnes := range(l.size()).filter(func(i: int) -> bool: return l[i] != null and (quoi == "" or RpgData.item(str(l[i]["id"])).get("type", "") == quoi))
	return _un(bonnes) if not bonnes.is_empty() and h.randf() < 0.93 else h.randi_range(-1, l.size())


## Celui qui a une raison de le faire, le plus souvent.
func _qui(k: String) -> String:
	var l: Array = []
	match k:
		"goods_buy", "goods_sell": l = ids.filter(func(c: String) -> bool: return w.chars[c].has("transport") and (k == "goods_buy" or w.cargo_count(c) > 0))
		"cart_ride", "cart_dismiss", "_bandits", "_caisses": l = ids.filter(func(c: String) -> bool: return w.chars[c].has("transport"))
		"attack", "_coup": l = ids.filter(func(c: String) -> bool: return w.suited(w.pc(c)))
		"_attendre": l = ids.filter(func(c: String) -> bool: return w.pc(c).retour > 0.0 or w.pc(c).depart > 0.0)
		"_ko": l = ids.filter(func(c: String) -> bool: return w.pc(c).dead)
	if k.begins_with("pet_"):
		l = ids.filter(func(c: String) -> bool: return w.ents.has(w.pc(c).pet))
	return _un(l) if not l.is_empty() and h.randf() < 0.85 else _un(ids)


func _ordre() -> Dictionary:
	var k: String = _un(tirage)
	var cid := _qui(k)
	var e := w.pc(cid)
	var c: Dictionary = w.chars[cid]
	var lui := w.pc(_un(ids))
	w.fx = []
	var o := {"k": k}
	# On se rapproche souvent, sinon rien ne se ferait.
	var chez: String = {"job_set": "metiers_%d", "cart_buy": "transports_%d", "horse_buy": "transports_%d", "goods_buy": "comptoir_%d", "goods_sell": "comptoir_%d", "travel": "teleporteur_%d"}.get(k, "")
	var hasard := h.randf()
	if chez != "" and hasard < 0.9:
		_aller(e, _pnj(chez % h.randi_range(1, 7)) if k != "goods_sell" or w.job_of(cid) != "voleur" or h.randf() < 0.1 else _pnj("receleur"))
	elif k in ["attack", "_coup", "_bandits", "_caisses"] and hasard < 0.9 or hasard < 0.15:
		_aller(e, dehors, 250.0)
	elif hasard < 0.25:
		_aller(e, _pnj("receleur"))
	if k in ["attack", "_coup"] and h.randf() < 0.9:
		lui = _ennemi(e, lui)
	if k in ["attack", "_coup"] and (h.randf() < 0.9 or lui.pos.distance_to(e.pos) > 2000.0):
		_aller(lui, e.pos)
	if not k in ["attack", "_coup"] and h.randf() < 0.5:   # le convoi, et son escorte
		_aller(w.pc(ids[2]), e.pos, 300.0)
	for x: String in ids:
		var o2 := w.pc(x)
		if w.ents.has(o2.cart) and h.randf() < 0.9:
			_aller(w.ents[o2.cart], o2.pos, 150.0 if h.randf() < 0.95 else 1500.0)
	match k:
		"job_set": o["m"] = _un(["marchand", "voleur", "chasseur", "marchand", "voleur", "", "plombier"])
		"job_suit", "horse_ride", "pet_garde", "cart_ride": o["on"] = h.randf() < 0.65
		"cart_buy": o["t"] = _un(RpgData.section("transports").keys() + ["fusee"])
		"horse_buy": o.merge({"h": _un(RpgData.section("chevaux").keys() + ["cheval_99"]), "n": h.randi_range(1, 4)} if RpgData.section("chevaux") else {"h": "cheval_%d" % h.randi_range(1, 7), "n": h.randi_range(1, 4)})
		"goods_buy":
			var ici := w.town_at(e.pos)
			var l := caisses.filter(func(g: String) -> bool: return RpgData.item(g).get("ville", "") == ici)
			o.merge({"g": _un(l) if not l.is_empty() and h.randf() < 0.95 else _un(caisses), "n": h.randi_range(0, 30)})
		"goods_sell":
			var l := w._cargo(cid).keys()
			o["g"] = "" if h.randf() < 0.6 else (_un(l) if not l.is_empty() else _un(caisses))
		"use": o["i"] = _case(c["inv"], _un(["monture", "transport", "familier", "parchemin"]))
		"pet_put": o.merge({"i": _case(c["inv"]), "to": h.randi_range(-1, 31), "n": h.randi_range(0, 5)})
		"pet_take": o.merge({"i": _case(w.pet_bag(cid)), "to": h.randi_range(-1, 41), "n": h.randi_range(0, 5)})
		"pet_move": o.merge({"a": _case(w.pet_bag(cid)), "b": h.randi_range(-1, 31)})
		"pet_split": o.merge({"i": _case(w.pet_bag(cid)), "n": h.randi_range(0, 5)})
		"travel":
			o["ville"] = _un(villes)
			if h.randf() < 0.5:
				c["or"] = int(c["or"]) + 20000
				o["_or"] = c["or"]
	var avant := [ids.map(func(x: String) -> Array: return _ou(w.pc(x))), w.time]
	var but := ""
	if k == "attack":
		var t: RpgWorld.Ent = w.ents[lui.cart] if w.ents.has(lui.cart) and h.randf() < 0.5 else lui
		o["t"] = t.id
		but = "%d %s" % [ids.find(lui.cid), "transport" if t != lui else "joueur"]
	var out := {}
	if k.begins_with("_"):
		out = _a_part(e, lui, o)
	else:
		w.command(cid, o)
	if but != "":
		o["t"] = but
	var chutes := []
	var bandits := []
	for id: int in w.ents.keys():
		var x: RpgWorld.Ent = w.ents[id]
		if x.kind == "drop":
			chutes.append([x.item.duplicate(), x.prio])
			w._remove(x)
		elif x.kind == "mob":
			bandits.append(x.type)
			w._remove(x)
	var fiches := {}
	var bien := false
	for i in N:
		var f := _fiche(w.pc(ids[i]))
		if ids[i] == cid:
			bien = not f["dits"].any(func(l: Array) -> bool: return l[1] == "warn")
		var t := JSON.stringify(f, "", false, true)
		if dernier.get(i, "") != t:
			dernier[i] = t
			fiches[str(i)] = f
		w.logs[ids[i]].clear()
	out.merge({"qui": ids.find(cid), "o": o, "pos": avant[0], "temps": avant[1], "fiches": fiches, "bien": bien, "chutes": chutes, "bandits": bandits,
		"effets": w.fx.map(func(f: Dictionary) -> Array: return [f["txt"], f["k"], f["x"], f["y"], f.get("skill", {}).get("id", "")])})
	return out


func _ou(e: RpgWorld.Ent) -> Array:
	return [e.pos.x, e.pos.y] + ([w.ents[e.cart].pos.x, w.ents[e.cart].pos.y] if w.ents.has(e.cart) else [])


func _ennemi(e: RpgWorld.Ent, sinon: RpgWorld.Ent) -> RpgWorld.Ent:
	var l := ids.filter(func(x: String) -> bool: return x != e.cid and w.suited(w.pc(x)) and w.suited(e) and w.job_of(x) != w.job_of(e.cid) and "voleur" in [w.job_of(x), w.job_of(e.cid)])
	return w.pc(_un(l)) if not l.is_empty() else sinon


## Ce qui n'est pas un ordre.
func _a_part(e: RpgWorld.Ent, lui: RpgWorld.Ent, o: Dictionary) -> Dictionary:
	var out := {}
	var c: Dictionary = w.chars[e.cid]
	match o["k"]:
		"_coup":
			var t: RpgWorld.Ent = w.ents[lui.cart] if w.ents.has(lui.cart) and h.randf() < 0.5 else lui
			if t.dead or e.dead or not w.can_hit(e, t) or t.pos.distance_to(e.pos) > 900.0:
				o["k"] = "_rien"
				return out
			out["sur"] = [ids.find(lui.cid), t != lui]
			if h.randf() < 0.25:
				t.hp = 3.0
				out["vie"] = 3.0
			var graine := h.randi()
			w.rng.seed = graine
			var r := RandomNumberGenerator.new()
			r.seed = graine
			out["tirages"] = range(12).map(func(_i: int) -> float: return r.randf())
			var magie := h.randf() < 0.4
			var fort := h.randf_range(0.3, 3.0)
			out["coup"] = [0.0 if magie else float(e.st["phys"]) * fort, (float(e.st["mag"]) + 20.0) * fort if magie else 0.0, 0.4 if h.randf() < 0.3 else 0.0, _un(["feu", "glace", "foudre", "poison", "terre"]) if h.randf() < 0.3 else ""]
			w._skill_hit(e, t, out["coup"][0], out["coup"][1], out["coup"][2], out["coup"][3])
		"_caisses", "_ramasser":
			if e.dead:
				o["k"] = "_rien"
				return out
			var l := []
			for i in (h.randi_range(1, 3) if o["k"] == "_caisses" else 1):
				var it := {"id": _un(caisses), "q": h.randi_range(1, 25), "plus": 0, "rar": 0, "uid": 0} if o["k"] == "_caisses" else _objet({"uid": 0})
				if o["k"] == "_caisses" and h.randf() < 0.6:
					it.merge({"de": _un([e.cid, lui.cid]), "paye": h.randi_range(0, 3000)})
				it["uid"] = 0
				var d := w._new_ent("drop", str(it["id"]), e.pos + Vector2(i * 8, 0))
				d.item = it.duplicate(true)
				d.ne = w.time
				d.prio = ["", e.cid, lui.cid][h.randi_range(0, 2)]
				d.prio_t = w.time + 5.0
				d.expire = w.time + 1000.0
				l.append([it, d.prio, d.pos.x, d.pos.y, d.id])
			var familier: bool = o["k"] == "_ramasser" and w.ents.has(e.pet)
			out["familier"] = familier
			var non := w._pickup(e, w.ents[l[0][4]], familier)
			if non != "" and not familier:
				w.tell(e, non, "warn")
			elif non != "" and w._pet_can_take(e, w.ents[l[0][4]].item):
				w.tell(e, Langue.m("jeu.mon", [w.ents[e.pet].name, non]), "warn")
			for x: Array in l:
				x.pop_back()
			out["objets"] = l
		"_attendre":
			w.time += _un([0.0, 5.0, 11.0, 60.0, 151.0, 301.0])
			out["temps2"] = w.time
			for x: String in ids:
				var p := w.pc(x)
				if p.depart > 0.0:
					w._tick_den(p)
				if p.retour > 0.0 and w.time >= p.retour:
					w._home_go(p)
		"_bandits":
			if w.ents.has(e.cart) and w.cargo_count(e.cid) > 0:
				w._spawn_bandits(w.ents[e.cart], e)
			else:
				o["k"] = "_rien"
		"_ko":
			e.dead = not e.dead if h.randf() < 0.3 else false
			e.hp = 0.0 if e.dead else e.hp_max
			out["ko"] = e.dead
			if e.dead:   # on ne l'attaque plus
				for x: String in ids:
					if int(w.pc(x).task.get("t", 0)) == e.id:
						w.pc(x).task = {"k": "idle"}
		"_don":
			c["or"] = int(c["or"]) + _un([100, 50000, 2000000])
			out["or"] = c["or"]
			if h.randf() < 0.5 and w.job_of(e.cid) != "":
				c["metiers"][w.job_of(e.cid)] = h.randi_range(0, 6000000)
			out["metiers"] = c.get("metiers", {}).duplicate()
			w._dirty[e.cid] = true
		"_oublier":
			for k: String in w._demand.keys():
				w._demand[k] = float(w._demand[k]) * 0.97
				if float(w._demand[k]) < 0.01:
					w._demand.erase(k)
		"_blesser":
			var x := h.randf()
			if w.ents.has(e.cart):
				w.ents[e.cart].hp = w.ents[e.cart].hp_max * x
			out["part"] = x
		"_depart":
			var prot: float = w._prot.get(e.cid, 0.0)
			w.leave(e.cid)
			w.join(c)
			w._prot[e.cid] = prot   # sur le serveur Rust, revenir tout de suite ne fait pas perdre sa protection
			w.pc(e.cid).pos = e.pos
			w.pc(e.cid).hp = e.hp
			w.pc(e.cid).dead = e.dead
			w._regrid(w.pc(e.cid))
	return out


func _fiche(e: RpgWorld.Ent) -> Dictionary:
	var cid := e.cid
	var c: Dictionary = w.chars[cid]
	var sac := func(l: Array) -> String: return "".join(l.map(func(o: Variant) -> String: return "- " if o == null else "%s.%d.%d.%s " % [o["id"], int(o["q"]), int(o["uid"]), snappedf(float(o.get("vie", 0.0)), 0.1)]))
	var tr := w._cart_view(e)
	tr.erase("id")
	var fam := w._pet_view(e)
	if not fam.is_empty():
		fam = {"type": fam["type"], "garde": fam["garde"], "sac": sac.call(fam["sac"])}
	var cours := w._prices_view(e)
	return {"dits": w.logs.get(cid, []).map(func(l: Array) -> Array: return [l[1], l[2]]), "sac": sac.call(c["inv"]), "fam": fam, "transport": tr, "cours": cours, "cheval": w._horse_view(e),
		"achats": c.get("achats", {}) if c.has("achats") else {}, "nombres": [c["or"], c["xp"], snappedf(e.hp, 0.001), e.pos.x if not e.dead else 0.0, e.pos.y if not e.dead else 0.0],
		"metier": [w.job_of(cid), w.suited(e), w.job_level(cid), w.job_points(cid), w.job_next(cid)], "heures": [snappedf(e.retour, 0.1), snappedf(e.depart, 0.1), snappedf(maxf(0.0, float(w._prot.get(cid, 0.0)) - w.time), 0.1)],
		"usure": c["eq"].values().map(func(o: Dictionary) -> float: return snappedf(float(o.get("dur", 0.0)), 0.01)), "but": str(e.task.get("k", "idle")), "retour": str(c.get("ville_retour", ""))}.duplicate(true)
