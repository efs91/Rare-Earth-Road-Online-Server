extends SceneTree
## Donne au serveur Rust de quoi vérifier ce qui se fait à plusieurs : le vrai monde de Godot joue des ordres au hasard entre huit joueurs
## (groupes, butin et expérience partagés, duels, échanges, guildes), et tout est noté (jeu/src/essais_groupes.rs refait la même chose).
## Voir verifier.bat. À lancer plusieurs fois en même temps : target/groupes_1.json, groupes_2.json... chacune ses tirages.


class Essai extends "res://scripts/rpg/monde_routes.gd":
	func _update_outdoor_mobs() -> void:
		pass


class Rangement extends RpgStore:
	var numero := 0
	func _init() -> void:
		pass
	func existe(_cid: String) -> bool:
		return true
	func guildes() -> Array:
		return []
	func new_guilde_id() -> String:
		numero += 1
		return "g%d" % numero
	func save_guilde(_g: Dictionary) -> void:
		pass
	func delete_guilde(_id: String) -> void:
		pass
	func save_char(_c: Dictionary) -> void:
		pass
	func journal(_cid: String, _what: String, _data: Dictionary) -> void:
		pass


const RpgGuildes := preload("res://scripts/rpg/rpg_guildes.gd")
const N := 8
const NOMS := ["Les Gloupons", "Épée d'or", "ab", "Vent-du-Nord", "  Les   Braves ", "x_y_z", "les gloupons", "Un nom bien trop long pour une guilde", "Lune 7"]
## Chaque ordre, et combien de fois il est tiré.
const ORDRES := {"party_invite": 12, "party_accept": 14, "party_refuse": 1, "party_leave": 1, "party_mode": 4, "ping": 1, "duel_ask": 6, "duel_accept": 7, "duel_refuse": 1, "_coup": 14, "trade_ask": 7, "trade_accept": 8, "trade_refuse": 1,
	"trade_put": 16, "trade_take": 3, "trade_gold": 6, "trade_ok": 16, "trade_cancel": 1, "_surveiller": 1, "guild_create": 6, "guild_ask": 8, "guild_accept": 9, "guild_refuse": 1, "guild_leave": 3, "guild_sp": 6, "guild_or_put": 5, "guild_or_take": 5,
	"stock_put": 10, "stock_take": 8, "stock_move": 5, "stock_vers": 4, "stock_page": 3, "_ramasser": 9, "_victoire": 7, "_depart": 2, "_ko": 3, "_attente": 3, "_don": 3}

var w: Essai
var h := RandomNumberGenerator.new()
var tirage: Array = []
var ids: Array = []
var dernier := {}
var objets: Array
var ville: Vector2
var dehors: Vector2


func _initialize() -> void:
	w = Essai.new()
	w.vm = null
	w.store = Rangement.new()
	w.setup()
	for id: int in w.ents.keys():
		if w.ents[id].kind == "mob":
			w._remove(w.ents[id])
	var fichier: String = OS.get_cmdline_user_args()[0]
	h.seed = int(fichier.get_file()) + 700
	for k: String in ORDRES:
		for i in ORDRES[k]:
			tirage.append(k)
	objets = RpgData.section("objets").keys().filter(func(k: String) -> bool: return not RpgData.item(k).get("type", "") in ["marchandise", "monture", "transport", "familier", "quete"])
	ville = (w.ents[w.npc_ids["guilde_1"]] as RpgWorld.Ent).pos
	dehors = ville
	while w.in_town(dehors) or w.in_town(dehors + Vector2(300, 300)):
		dehors += Vector2(-320, 0)
	var debut := []
	for i in N:
		var c: Dictionary = RpgWorld.new_character("g%d" % i, "essai", "Essai%d" % i, "#4fc3f7", {})
		c.merge({"niveau": h.randi_range(1, 99), "str": h.randi_range(10, 200), "int": h.randi_range(10, 200), "objets_v": 2, "briques": true, "carte": "grandes_routes", "pos": [ville.x, ville.y], "or": h.randi_range(0, 60000), "sp": h.randi_range(0, 5000)}, true)
		c["competences"] = {"oeil_aigle": 2, "pas_chasseur": 2} if i % 3 == 0 else {}
		for k in RpgWorld.bag_places():
			c["inv"][k] = _objet(c) if h.randf() < [0.3, 0.9, 0.5, 1.0][i % 4] else null
		w.join(c)
		ids.append(str(c["id"]))
		w.logs[ids[i]].clear()
		debut.append(c.duplicate(true))
	var ordres := []
	for i in 2600:
		w.time += 0.1 if h.randf() < 0.1 else 10.0
		ordres.append(_ordre())
	var s := FileAccess.open(fichier, FileAccess.WRITE)
	s.store_string(JSON.stringify({"persos": debut, "ordres": ordres}, "", false, true))
	s.close()
	print("%d ordres, %d guildes à la fin" % [ordres.size(), w.guildes.size()])
	quit()


func _objet(c: Dictionary) -> Dictionary:
	var id: String = objets[h.randi_range(0, objets.size() - 1)] if h.randf() < 0.4 else ["gelee", "elem_feu", "potion_vie_1", "epee_1"][h.randi_range(0, 3)]
	c["uid"] = int(c["uid"]) + 1
	return {"id": id, "q": h.randi_range(1, RpgData.stack_max(id)), "plus": h.randi_range(0, 3) if RpgData.stack_max(id) == 1 else 0, "rar": 0, "uid": int(c["uid"]) - 1}


func _aller(e: RpgWorld.Ent) -> void:
	var x := h.randf()
	var centre := ville
	var loin := 60.0
	if x > 0.93:
		loin = 2200.0
	elif x > 0.75:
		centre = dehors
		loin = 250.0
	e.pos = centre + Vector2.from_angle(h.randf() * TAU) * h.randf() * loin
	w._regrid(e)


func _un(l: Array) -> Variant:
	return l[h.randi_range(0, l.size() - 1)]


## Celui qui a une raison de le faire, le plus souvent : une demande en attente, un échange, une guilde...
func _qui(k: String) -> String:
	if h.randf() < 0.15:
		return _un(ids)
	var l: Array = []
	match k:
		"party_accept", "party_refuse": l = w.invites.keys()
		"duel_accept", "duel_refuse": l = w.duel_asks.keys()
		"trade_accept", "trade_refuse": l = w.trade_asks.keys()
		"guild_accept", "guild_refuse": l = w.guilde_asks.keys()
		"trade_put", "trade_take", "trade_gold", "trade_cancel": l = w.trades.keys()
		"trade_ok": l = w.trades.keys().filter(func(c: String) -> bool: return bool(w.trades[c]["init"]) != bool(w.trades[w.trades[c]["with"]]["ok"]))
		"_coup": l = w.duels.keys()
		"party_mode": l = w.parties.values().map(func(p: Dictionary) -> String: return p["chef"])
		"guild_create": l = ids.filter(func(c: String) -> bool: return not w.guilde_de.has(c))
	if k.begins_with("stock_") or k in ["guild_ask", "guild_sp", "guild_or_put", "guild_or_take", "guild_leave"]:
		l = w.guilde_de.keys()
	return _un(l) if not l.is_empty() else _un(ids)


func _case(l: Array) -> int:
	var bonnes := range(l.size()).filter(func(i: int) -> bool: return l[i] != null)
	return _un(bonnes) if not bonnes.is_empty() and h.randf() < 0.95 else h.randi_range(-1, l.size())


func _ordre() -> Dictionary:
	var k: String = _un(tirage)
	var cid := _qui(k)
	var e := w.pc(cid)
	var lui := w.pc(_un(ids))
	w.fx = []
	# On se rapproche souvent, sinon rien ne se ferait.
	if h.randf() < 0.5:
		_aller(e)
	if h.randf() < 0.3:
		_aller(lui)
	var maitre := k.begins_with("guild_") or k.begins_with("stock_")
	if maitre and h.randf() < 0.9:
		e.pos = ville + Vector2.from_angle(h.randf() * TAU) * 60.0
	for paire: Array in [["duel_accept", w.duel_asks], ["trade_accept", w.trade_asks]]:
		if k == paire[0] and w.pc(str(paire[1].get(cid, ""))) != null and h.randf() < 0.8:
			var o := w.pc(str(paire[1][cid]))
			e.pos = o.pos + Vector2(40, 0)
	if k == "duel_ask" and h.randf() < 0.8:
		e.pos = dehors
		lui.pos = dehors + Vector2(50, 0)
	if k == "trade_ask" and h.randf() < 0.8:
		lui.pos = e.pos + Vector2(50, 0)
	if k == "trade_ok" and w.trades.has(cid) and h.randf() < 0.7:
		w.pc(w.trades[cid]["with"]).pos = e.pos + Vector2(50, 0)
	for x: String in ids:
		w._regrid(w.pc(x))
	if k == "duel_accept" and (w.duels.has(cid) or w.duels.has(str(w.duel_asks.get(cid, "")))):
		k = "_rien"   # Godot laissait commencer un deuxième duel ; le serveur Rust le refuse
	var c: Dictionary = w.chars[cid]
	var o := {"k": k}
	match k:
		"party_invite", "duel_ask", "trade_ask", "guild_ask":
			o["t"] = lui.id
		"party_mode":
			o["mode"] = _un(["full", "normal"])
		"ping":
			o.merge({"x": h.randf_range(-100, 200000), "y": h.randf_range(0, 90000)})
		"trade_put":
			o["i"] = _case(c["inv"])
		"trade_take":
			o["u"] = int(_un(w.trades[cid]["items"])) if w.trades.has(cid) and not w.trades[cid]["items"].is_empty() else 3
		"trade_gold":
			o["n"] = h.randi_range(-1, int(c["or"]) + (50 if h.randf() < 0.2 else 0))
		"guild_create":
			o["nom"] = _un(NOMS)
			if h.randf() < 0.7:
				c["or"] = int(c["or"]) + 10000
				o["_or"] = c["or"]
		"guild_sp":
			o["n"] = h.randi_range(0, int(c["sp"]) + 3)
		"guild_or_put":
			o["n"] = h.randi_range(0, int(c["or"]) + 3)
		"guild_or_take":
			o["n"] = h.randi_range(0, int(RpgGuildes.de(w, cid).get("or", 0)) + 3)
	if k.begins_with("stock_"):
		_coffre(e, o)
	var out := {}
	if k.begins_with("_"):
		out = _a_part(e, lui, o)
	else:
		w.command(cid, o)
	# Les deux joueurs qui ont bougé, l'ordre, et la fiche de tous ceux pour qui elle a changé.
	var pos := ids.map(func(x: String) -> Array: return [w.pc(x).pos.x, w.pc(x).pos.y])
	if o.has("t"):
		o["t"] = ids.find(lui.cid)
	var fiches := {}
	for i in N:
		var f := _fiche(w.pc(ids[i]))
		var t := JSON.stringify(f, "", false, true)
		if dernier.get(i, "") != t:
			dernier[i] = t
			fiches[str(i)] = f
		w.logs[ids[i]].clear()
	out.merge({"qui": ids.find(cid), "o": o, "pos": pos, "temps": w.time, "fiches": fiches, "effets": w.fx.map(func(f: Dictionary) -> Array: return [f["txt"], f["k"], f["x"], f["y"], f.get("skill", {}).get("id", "")])})
	return out


func _coffre(e: RpgWorld.Ent, o: Dictionary) -> void:
	o["g"] = true
	var g := RpgGuildes.de(w, e.cid)
	var p := h.randi_range(0, 5) if h.randf() < 0.2 else e.gcoffre
	if h.randf() < 0.7:
		o["p"] = p
	else:
		p = e.gcoffre
	if o["k"] == "stock_page":
		o["p"] = h.randi_range(-1, 5)
		return
	var page: Array = RpgGuildes.page(w, e.cid, p) if not g.is_empty() else []
	var a := _case(page)
	match o["k"]:
		"stock_put":
			o["i"] = _case(w.chars[e.cid]["inv"])
			return
		"stock_take":
			o["i"] = a
		"stock_move":
			o.merge({"a": a, "b": _case(page)})
		"stock_vers":
			o.merge({"a": a, "vers": h.randi_range(-1, 5)})
	var x := h.randf()
	if x < 0.7 and a >= 0 and a < page.size():
		o["cle"] = "%s/%d" % [page[a]["id"], page[a]["uid"]]
	elif x < 0.8:
		o["cle"] = "epee_1/99999"


## Ce qui n'est pas un ordre.
func _a_part(e: RpgWorld.Ent, lui: RpgWorld.Ent, o: Dictionary) -> Dictionary:
	var out := {}
	var c: Dictionary = w.chars[e.cid]
	match o["k"]:
		"_coup":
			var t := w.pc(str(w.duels.get(e.cid, "")))
			if t == null or t.dead or e.dead or t.pos.distance_to(e.pos) > 900.0:
				o["k"] = "_rien"
				return out
			if h.randf() < 0.4:   # pour finir des duels
				t.hp = 3.0
				out["vie"] = 3.0
			var graine := h.randi()
			w.rng.seed = graine
			var r := RandomNumberGenerator.new()
			r.seed = graine
			out["tirages"] = range(12).map(func(_i: int) -> float: return r.randf())
			var magie := h.randf() < 0.4
			var fort := h.randf_range(0.5, 6.0)
			out["coup"] = [0.0 if magie else float(e.st["phys"]) * fort, (float(e.st["mag"]) + 20.0) * fort if magie else 0.0, 0.4 if h.randf() < 0.3 else 0.0, _un(["feu", "glace", "foudre", "poison", "terre"]) if h.randf() < 0.3 else ""]
			w._skill_hit(e, t, out["coup"][0], out["coup"][1], out["coup"][2], out["coup"][3])
		"_surveiller":
			w._check_trades()
		"_ramasser" when e.dead:
			o["k"] = "_rien"
		"_ramasser":
			var it := {"id": "or", "q": h.randi_range(1, 500), "plus": 0, "rar": 0} if h.randf() < 0.4 else _objet({"uid": 0})
			it["uid"] = 0
			var d := w._new_ent("drop", str(it["id"]), e.pos)
			d.item = it.duplicate(true)
			d.prio = ["", e.cid, lui.cid][h.randi_range(0, 2)]
			d.prio_t = w.time + 5.0
			out["objet"] = it
			out["pour"] = d.prio
			var non := w._pickup(e, d)
			if non != "":
				w.tell(e, non, "warn")
			for id: int in w.ents.keys():
				if w.ents[id].kind == "drop":
					out["reste"] = int(w.ents[id].item["q"])
					w._remove(w.ents[id])
		"_victoire":
			var type: String = _un(RpgData.section("monstres").keys().filter(func(k: String) -> bool: return not RpgData.monster(k).get("unique", false)))
			var m := w._new_ent("mob", type, e.pos)
			m.level = int(RpgData.monster(type)["niveau"])
			m.variant = _un(["normal", "champion", "geant"])
			m.dmg_by = {e.id: h.randf_range(1, 100)}
			if h.randf() < 0.4 and lui != e:
				m.dmg_by[lui.id] = h.randf_range(1, 100)
			out.merge({"type": type, "variante": m.variant, "parts": m.dmg_by.keys().map(func(id: int) -> Array: return [ids.find(w.ents[id].cid), m.dmg_by[id]])})
			w._reward(m, e)
			w._remove(m)
		"_depart":
			w.leave(e.cid)
			for demandes: Dictionary in [w.invites, w.duel_asks, w.trade_asks, w.guilde_asks]:   # le serveur Rust oublie aussi ce qu'il proposait
				for x: String in demandes.keys():
					if demandes[x] == e.cid:
						demandes.erase(x)
			w.join(c)
			w.pc(str(c["id"])).pos = e.pos
			w.pc(str(c["id"])).hp = e.hp
			w.pc(str(c["id"])).dead = e.dead
		"_ko":
			e.dead = not e.dead if h.randf() < 0.3 else false
			e.hp = 0.0 if e.dead else e.hp_max
			out["ko"] = e.dead
		"_attente":
			if float(c.get("guilde_quittee", 0.0)) > 0.0:
				out["heures"] = _un([25, 25, 20, 3])
				c["guilde_quittee"] = Time.get_unix_time_from_system() - out["heures"] * 3600.0 + 60.0
		"_don":   # de quoi donner aux guildes
			c["sp"] = int(c["sp"]) + _un([100, 5000, 2000000])
			out["sp"] = c["sp"]
	return out


func _fiche(e: RpgWorld.Ent) -> Dictionary:
	var cid := e.cid
	var c: Dictionary = w.chars[cid]
	var nom := func(d: Dictionary) -> String: return str(w.chars.get(str(d.get(cid, "")), {}).get("nom", ""))
	var g: Dictionary = w.parties.get(str(w.party_of.get(cid, "")), {})
	var groupe: Array = w._party_view(cid)
	for m: Array in groupe:
		m[0] = ids.find(w.ents[int(m[0])].cid)
	var pres := false
	for x: RpgWorld.Ent in w.near_ents(e.pos, 1):
		if x.kind == "npc" and x.pos.distance_to(e.pos) < RpgWorld.NEAR_NPC * 2.0 and RpgData.npc(x.type).get("guilde", false):
			pres = true
	var sac := ""
	for it in c["inv"]:
		sac += "-" if it == null else "%s.%d.%d.%d " % [it["id"], it["q"], it.get("plus", 0), it.get("uid", 0)]
	var dits := []
	for m: Array in w.logs[cid]:
		dits.append(m[4].duplicate(true) if str(m[2]) == "event" else [m[1], m[2]])
	var duel: RpgWorld.Ent = w.ents.get(int(w.pc_of.get(str(w.duels.get(cid, "")), 0)))
	return {"dits": dits, "sac": sac, "nombres": [c["niveau"], c["xp"], c["or"], c["sp"], e.hp, c["stats"]["monstres"]], "nom_guilde": RpgGuildes.nom(w, cid), "attend": RpgGuildes.attente(w, cid) > 0.0,
		"groupe": groupe, "chef": str(g.get("chef", "")) == cid, "partage": str(g.get("partage", "normal")), "invite": nom.call(w.invites), "duel_demande": nom.call(w.duel_asks), "duel": ids.find(duel.cid) if duel != null else -1,
		"echange": w._trade_view(cid).duplicate(true), "echange_demande": nom.call(w.trade_asks), "guilde": RpgGuildes.vue(w, e, pres).duplicate(true),
		"guilde_demande": [nom.call(w.guilde_asks), str(RpgGuildes.de(w, str(w.guilde_asks.get(cid, ""))).get("nom", ""))]}
