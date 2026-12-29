extends SceneTree
## Donne au serveur Rust de quoi vérifier les quêtes : le vrai monde de Godot en joue au hasard, et tout est noté après chaque geste
## (jeu/src/essais_quetes.rs refait la même chose). Voir verifier.bat. En deux moitiés, à lancer en même temps : target/quetes_1.json et target/quetes_2.json.


class Essai extends "res://scripts/rpg/monde_routes.gd":
	func _update_outdoor_mobs() -> void:
		pass


const HASARD := ["bandits", "voler", "escorte"]   # la route décide au hasard quand on est attaqué

var w: Essai
var h := RandomNumberGenerator.new()
var quetes: Array
var rares := []
var vus := 0


func _initialize() -> void:
	w = Essai.new()
	w.vm = null
	w.setup()
	for id: int in w.ents.keys():
		if w.ents[id].kind == "mob":
			w._remove(w.ents[id])
	quetes = RpgData.section("quetes").keys()
	for q: String in quetes:
		var etapes: Array = RpgData.quest(q).get("etapes", [])
		for i in etapes.size():
			if str(etapes[i]["k"]) in ["vagues", "choix", "porter"] or etapes[i].has("min") or str(etapes[i]["k"]) == "tuer" and etapes[i].has("lieu"):
				rares.append([q, i])
	var fichier: String = OS.get_cmdline_user_args()[0]
	var moitie := 1 if fichier.contains("_1") else 2
	h.seed = moitie * 100
	var parties := []
	for i in 130:
		parties.append(_partie(moitie * 1000 + i))
	var s := FileAccess.open(fichier, FileAccess.WRITE)
	s.store_string(JSON.stringify({"points": _points() if moitie == 1 else [], "parties": parties}, "", false, true))
	s.close()
	print("%d parties" % parties.size())
	quit()


func _points() -> Array:
	var l := []
	for q: String in quetes:
		var etapes: Array = RpgData.quest(q).get("etapes", [])
		for i in etapes.size():
			if str(etapes[i]["k"]) == "sol":
				l.append([q, i, RpgQuetes.points_sol(w, q, i, etapes[i]).map(func(p: Vector2) -> Array: return [p.x, p.y])])
	return l


func _un(l: Array) -> Variant:
	return l[h.randi_range(0, l.size() - 1)]


## Un personnage au milieu de l'histoire.
func _perso(n: int) -> RpgWorld.Ent:
	var c: Dictionary = RpgWorld.new_character("q%d" % n, "essai", "Essai%d" % n, "#4fc3f7", {})
	c.merge({"niveau": h.randi_range(1, 60), "objets_v": 2, "briques": true, "carte": "grandes_routes", "pos": [16000.0, 16000.0], "or": 1000}, true)
	c["inv"].fill(null)
	if h.randf() < 0.15:   # sac plein, ou presque
		for i in RpgWorld.bag_places() - h.randi_range(0, 1):
			c["inv"][i] = {"id": "epee_1", "q": 1, "plus": h.randi_range(0, 2), "rar": 0, "uid": 500 + i}
	c["quetes"] = {}
	for q: String in quetes:
		var d := RpgData.quest(q)
		var apres := str(d.get("apres", "")) if d.get("apres") != null else ""
		if int(d.get("niveau", 1)) <= int(c["niveau"]) and (apres == "" or c["quetes"].has(apres)) and h.randf() < 0.8:
			c["quetes"][q] = {"etat": "finie"}
	w.join(c)
	var e := w.pc(str(c["id"]))
	for i in 5:
		_commencer(e)
	return e


## Une quête prise plus tôt, à une étape au hasard.
func _commencer(e: RpgWorld.Ent) -> void:
	var l := w.quests_available(e.cid)
	var st := {"etat": "en_cours", "n": 0}
	var q := ""
	if h.randf() < 0.4:   # une étape rare, quel que soit son niveau
		var r: Array = _un(rares)
		q = r[0]
		st["e"] = r[1]
	elif not l.is_empty():
		q = _un(l)
		var n: int = RpgData.quest(q).get("etapes", []).size()
		if n > 0:
			st["e"] = h.randi_range(0, n - 1)
	if q == "" or w.chars[e.cid]["quetes"].has(q):
		return
	w.chars[e.cid]["quetes"][q] = st
	RpgQuetes.commencer(w, e, q)


func _aller(e: RpgWorld.Ent, p: Vector2) -> void:
	e.pos = p
	w._regrid(e)


func _pres(e: RpgWorld.Ent, lieu: String, loin := 60.0) -> void:
	_aller(e, RpgQuetes.place(w, lieu) + Vector2.from_angle(h.randf() * TAU) * h.randf() * loin)


func _donner(e: RpgWorld.Ent, id: String, n: int) -> Array:
	w._add_item(e.cid, {"id": id, "q": n, "plus": 0, "rar": 0})
	return ["donner", id, n]


## Un geste, le plus souvent celui qui fait avancer une quête.
func _geste(e: RpgWorld.Ent) -> Array:
	var qs := RpgQuetes.en_cours(w, e.cid)
	var pretes := w.quests_ready(e.cid)
	var x := h.randf()
	if x < 0.04 and not qs.is_empty():
		var q: String = _un(qs)
		w.command(e.cid, {"k": "quest_drop", "q": q})
		return ["ordre", {"k": "quest_drop", "q": q}]
	if x < 0.25 or qs.is_empty():
		var l := w.quests_available(e.cid)
		var q: String = _un(l) if not l.is_empty() and h.randf() < 0.9 else _un(quetes)
		_pres(e, str(RpgData.quest(q)["pnj"]))
		w.command(e.cid, {"k": "quest_accept", "q": q})
		return ["ordre", {"k": "quest_accept", "q": q}]
	if x < 0.45 and not pretes.is_empty() or x < 0.28:
		var q: String = _un(pretes) if not pretes.is_empty() else _un(quetes)
		_pres(e, RpgQuetes.receveur(q), 150.0)
		w.command(e.cid, {"k": "quest_done", "q": q})
		return ["ordre", {"k": "quest_done", "q": q}]
	if x < 0.5:
		return _parler(e, _un(w.npc_ids.keys()))
	if x < 0.53:
		return _battre(e, _un(RpgData.section("monstres").keys()), "normal")
	if x < 0.6 and pretes.size() < qs.size():
		return _passer(e)
	var q: String = _un(qs)
	var st: Dictionary = w.chars[e.cid]["quetes"][q]
	var o := RpgQuetes.objectif(q, st)
	if o.is_empty():
		return _parler(e, RpgQuetes.receveur(q))
	match str(o["k"]):
		"parler":
			return _parler(e, str(o["pnj"]))
		"objet":
			if w.count_item(e.cid, str(o["objet"])) < int(o["n"]):
				return _donner(e, str(o["objet"]), h.randi_range(1, int(o["n"])))
			return _parler(e, str(o.get("pnj", RpgQuetes.receveur(q))))
		"porter":
			return _parler(e, str(o["de"]) if not st.get("pris", false) else str(o["pnj"]))
		"choix":
			var n: int = o["choix"].size()
			var c: Variant = h.randi_range(-1, n)
			if o.get("ordre", false):
				c = range(n)
				if h.randf() < 0.4:
					c.reverse()
			w.command(e.cid, {"k": "quest_choix", "q": q, "c": c})
			return ["ordre", {"k": "quest_choix", "q": q, "c": c}]
		"tuer", "vagues":
			var la: Array = RpgQuetes._vivants(w, w.quete_run.get(e.cid, {}).get(q, {}).get("monstres", []))
			if not la.is_empty() and h.randf() < 0.8:
				var i := h.randi_range(0, la.size() - 1)
				var m: RpgWorld.Ent = w.ents[la[i]]
				m.dead = true
				w._quest_kill(e, m, false)
				w._remove(m)
				return ["abattre", q, i]
			if o.has("lieu"):
				_pres(e, str(o["lieu"]), [300.0, 300.0, 1200.0, 2500.0][h.randi_range(0, 3)])
				return _passer(e)
			return _battre(e, str(o.get("monstre", "loupiot")), ["normal", str(o.get("variante", "champion")), "geant"][h.randi_range(0, 2)])
		"bandits":
			return _battre(e, "bandit_%d" % h.randi_range(1, 20), "normal")
		"sol":
			var choses: Dictionary = w.quete_run.get(e.cid, {}).get(q, {}).get("choses", {})
			if choses.is_empty():
				_pres(e, str(o["lieu"]), 1600.0)
				return _passer(e)
			var i: int = _un(choses.keys())
			var d: RpgWorld.Ent = w.ents[choses[i]]
			_aller(e, d.pos)
			RpgQuetes.ramasser(w, e, d)
			choses.erase(i)
			return ["ramasser", q, i]
		"lieu":
			_pres(e, str(o["lieu"]), 300.0)
			return _passer(e)
	RpgQuetes.progresser(w, e, str(o["k"]))
	return ["progresser", o["k"]]


func _parler(e: RpgWorld.Ent, pnj: String) -> Array:
	_pres(e, pnj)
	w._talk(e, w.ents[w.npc_ids[pnj]])
	return ["parler", pnj, w.ents[w.npc_ids[pnj]].say]


func _battre(e: RpgWorld.Ent, type: String, variante: String) -> Array:
	var m := w._new_ent("mob", type, e.pos)
	m.variant = variante
	w._quest_kill(e, m, false)
	w._remove(m)
	return ["battre", type, variante]


## Un passage : ce qui arrive tout seul.
func _passer(e: RpgWorld.Ent) -> Array:
	for q: String in RpgQuetes.en_cours(w, e.cid):
		if str(RpgQuetes.objectif(q, w.chars[e.cid]["quetes"][q]).get("k", "")) in HASARD:
			return ["rien"]
	if h.randf() < 0.1:   # le temps presse
		for q: String in RpgQuetes.en_cours(w, e.cid):
			if w.chars[e.cid]["quetes"][q].has("reste"):
				w.chars[e.cid]["quetes"][q]["reste"] = 0.4
				RpgQuetes.passage(w, e)
				return ["presser", q]
	RpgQuetes.passage(w, e)
	return ["passer"]


func _partie(n: int) -> Dictionary:
	var e := _perso(n)
	var c: Dictionary = w.chars[e.cid]
	w.logs[e.cid].clear()
	var debut: Dictionary = c.duplicate(true)
	var gestes := []
	var vie := e.hp
	for i in 60:
		w.time += 10.0
		vus = 0
		e.dead = false
		var g := _geste(e)
		gestes.append([g, e.pos.x, e.pos.y, w.time, _etat(e)])
		w.logs[e.cid].clear()
		for id: int in w.ents.keys():   # ce qui ne tenait pas dans le sac
			if w.ents[id].kind == "drop" and w.ents[id].cid == "":
				w._remove(w.ents[id])
	RpgQuetes.ranger(w, e.cid)
	w.leave(e.cid)
	return {"perso": debut, "vie": vie, "gestes": gestes}


func _etat(e: RpgWorld.Ent) -> Dictionary:
	var c: Dictionary = w.chars[e.cid]
	var dits := []
	for m: Array in w.logs[e.cid]:
		if str(m[2]) == "event":
			var ev: Dictionary = m[4].duplicate(true)
			if ev["k"] == "npc":
				ev.erase("id")
			dits.append(ev)
		else:
			dits.append([m[1], m[2]])
	var sac := ""
	for it in c["inv"]:
		sac += "-" if it == null else "%s.%d.%d " % [it["id"], it["q"], it.get("plus", 0)]
	var chutes := []
	var la := {}
	for id: int in w.ents:
		var x: RpgWorld.Ent = w.ents[id]
		if x.kind == "drop" and x.cid == "":
			chutes.append([x.item["id"], x.item["q"]])
	for q: String in w.quete_run.get(e.cid, {}):
		var run: Dictionary = w.quete_run[e.cid][q]
		var choses := []
		for i in run.get("choses", {}):
			choses.append(int(i))
		choses.sort()
		var monstres: Array = RpgQuetes._vivants(w, run.get("monstres", [])).map(func(id: int) -> Array: return [w.ents[id].type, w.ents[id].variant, w.ents[id].name, w.ents[id].hp_max, w.ents[id].target == e.id])
		if not choses.is_empty() or not monstres.is_empty():
			la[q] = [choses, monstres]
	return {"dits": dits, "quetes": c["quetes"].duplicate(true), "sac": sac, "nombres": [c["niveau"], c["xp"], c["or"], c["sp"], c["points"]], "dispo": w.quests_available(e.cid), "pretes": w.quests_ready(e.cid),
		"suivi": RpgQuetes.suivi(w, e), "chutes": chutes, "la": la}
