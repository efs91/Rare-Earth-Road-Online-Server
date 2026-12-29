extends SceneTree
## Donne au serveur Rust de quoi vérifier ses combats : le vrai monde de Godot joue des coups, des compétences, des monstres et des
## victoires, et tout est noté dans target/combats.json (jeu/src/essais.rs refait la même chose). Voir verifier.bat.


## Le vrai monde ; quand on le demande, un coup est noté au lieu d'être calculé.
class Essai extends "res://scripts/rpg/monde_routes.gd":
	var coups := []
	var noter_coups := false
	var figes := true

	func _update_outdoor_mobs() -> void:
		pass

	func _loot(_m: Ent) -> void:
		pass

	func _tick_mob(m: Ent) -> void:
		if not figes:
			super(m)

	func _skill_hit(e: Ent, t: Ent, phys: float, mag: float, slow: float, el: String = "") -> void:
		if noter_coups:
			coups.append([time, t.id, phys, mag, slow, el])
		else:
			super(e, t, phys, mag, slow, el)

	func _hit(a: Ent, t: Ent, phys: float, mag: float) -> float:
		if not noter_coups:
			return super(a, t, phys, mag)
		coups.append([time, t.id, phys, mag, 0.0, ""])
		return 1.0


const ETATS := {"phys": 0.25, "mag": 0.3, "def_phys": 0.2, "def_mag": 0.35, "critique": 0.5, "esquive": 0.4, "vitesse": -0.3, "choc": 1.0, "resiste": 0.0, "brulure": 12.0, "gel": 1.0}
const ELEMENTS := ["", "feu", "glace", "foudre", "terre"]
const PIECES := ["casque", "torse", "bottes", "pantalon", "epaules", "gants", "secondaire", "collier", "boucle", "anneau"]

var w: Essai
var h := RandomNumberGenerator.new()
var out := {}
var lieu := Vector2.ZERO
var numero := 0


func _initialize() -> void:
	w = Essai.new()
	w.vm = RpgVM.new(w)
	w.setup()
	h.seed = 29
	_peuple()
	for id: int in w.ents.keys():
		w._remove(w.ents[id])
	lieu = _plaine()
	out["lieu"] = [lieu.x, lieu.y]
	_coups()
	_victoires()
	_competences()
	_monstres()
	_divers()
	var s := FileAccess.open(OS.get_cmdline_user_args()[0], FileAccess.WRITE)
	s.store_string(JSON.stringify(out, "", true, true))
	s.close()
	print("%d coups, %d victoires, %d compétences, %d monstres" % [out["coups"].size(), out["victoires"].size(), out["competences"].size(), out["monstres"].size()])
	quit()


## Combien de monstres de plein air naissent dans un secteur sur sept.
func _peuple() -> void:
	var n := {}
	for y in ceili(float(w.h) / w.sector):
		for x in ceili(float(w.w) / w.sector):
			if (x + 3 * y) % 7 == 0:
				for id: int in w._populate_sector(Vector2i(x, y)):
					n[w.ents[id].type] = int(n.get(w.ents[id].type, 0)) + 1
	out["peuple"] = n


func _plaine() -> Vector2:
	while true:
		var c := Vector2i(h.randi_range(100, w.w - 100), h.randi_range(100, w.h - 100))
		var libre := true
		for y in range(-26, 27):
			for x in range(-26, 27):
				libre = libre and w.passable(c + Vector2i(x, y), true)
			if not libre:
				break
		if libre:
			return w._center(c)
	return Vector2.ZERO


## Un personnage au hasard, avec une arme de ce genre.
func _perso(arme: String, niveau: int, nu := false) -> RpgWorld.Ent:
	numero += 1
	var c: Dictionary = RpgWorld.new_character("e%d" % numero, "essai", "Essai%d" % numero, "#4fc3f7", {})
	c.merge({"niveau": niveau, "str": 10 + h.randi_range(0, niveau * 3), "int": 10 + h.randi_range(0, niveau * 3), "objets_v": 2, "briques": true, "carte": "grandes_routes", "pos": [lieu.x, lieu.y]}, true)
	c["eq"] = {}
	var objets := RpgData.section("objets")
	var bijou := {"res_feu": h.randi_range(0, 30), "res_glace": h.randi_range(0, 30), "res_foudre": h.randi_range(0, 30), "res_terre": h.randi_range(0, 30)}
	for place: String in ["arme"] + PIECES:
		if nu and place != "arme":
			continue
		var l := objets.keys().filter(func(k: String) -> bool:
			var d: Dictionary = objets[k]
			return (d.get("type", "") == "arme" and d.get("arme", "") == arme) if place == "arme" else d.get("slot", "") == place)
		if l.is_empty():
			continue
		c["eq"][place] = {"id": l[h.randi_range(0, l.size() - 1)], "q": 1, "uid": numero * 20 + c["eq"].size(), "plus": h.randi_range(0, 5), "rar": h.randi_range(0, 3), "dur": 40.0,
			"opt": bijou if place == "torse" else ({"crit_parade": h.randi_range(5, 40)} if place == "secondaire" else {})}
	w.join(c)
	return w.pc(str(c["id"]))


func _monstre(type: String, variant: String, pos: Vector2) -> RpgWorld.Ent:
	var d := RpgData.monster(type)
	var v: Dictionary = RpgData.section("variantes")[variant]
	var m := w._new_ent("mob", type, pos)
	m.level = int(d["niveau"])
	m.variant = variant
	m.hp_max = float(d["vie"]) * float(v["vie"])
	m.hp = m.hp_max
	m.speed = float(d["vitesse"])
	m.name = str(d["label"])
	m.wander_t = 9999.0
	m.zone = -1
	return m


func _etats(e: RpgWorld.Ent, qui: int) -> Array:
	for k: String in ETATS:
		if h.randf() < (0.06 if k in ["gel", "resiste"] else 0.2):
			e.buffs[k] = [ETATS[k], w.time + 50.0, qui]
	return _dire_etats(e, w.time)


static func _dire_etats(e: RpgWorld.Ent, t: float) -> Array:
	var l := []
	for k: String in e.buffs:
		l.append([k, e.buffs[k][0], float(e.buffs[k][1]) - t, str(e.buffs[k][3]) if (e.buffs[k] as Array).size() > 3 else ""])
	return l


func _type() -> String:
	var l := RpgData.section("monstres").keys()
	return l[h.randi_range(0, l.size() - 1)]


func _tirages(graine: int) -> Array:
	w.rng.seed = graine
	var r := RandomNumberGenerator.new()
	r.seed = graine
	return range(12).map(func(_i: int) -> float: return r.randf())


func _effets() -> Array:
	return w.fx.map(func(f: Dictionary) -> Array: return [f["txt"], f["k"], f["x"], f["y"], f.get("skill", {}).get("id", "")])


func _progres(c: Dictionary) -> Dictionary:
	return {"niveau": c["niveau"], "plus": c.get("niveaux_plus", 0), "xp": c["xp"], "sp": c["sp"], "part": c.get("sp_part", 0.0), "points": c["points"], "monstres": c["stats"]["monstres"], "morts": c["stats"]["morts"]}


func _coups() -> void:
	var armes := RpgData.section("armes").keys() + [""]
	var l := []
	for i in 2400:
		var e := _perso(armes[i % armes.size()], h.randi_range(1, 100))
		var c: Dictionary = w.chars[e.cid]
		c["competences"] = {"oeil_aigle": h.randi_range(1, 3), "pas_chasseur": h.randi_range(1, 3)} if i % 3 == 0 else {}
		c["xp"] = h.randi_range(0, RpgData.xp_need(int(c["niveau"])) - 1)
		if i % 5 == 0:
			c["a_cheval"] = {"n": 1 + i % 4, "vie": -1.0}
			e.horse = 1 + i % 4
		w._derive(e)
		e.hp = maxf(1.0, e.hp_max * h.randf())
		var type := _type()
		var unique: bool = RpgData.monster(type).get("unique", false)
		var m := _monstre(type, "unique" if unique else ["normal", "champion", "geant"][h.randi_range(0, 2)], lieu + Vector2(60, 0))
		m.hp = maxf(1.0, m.hp_max * h.randf_range(0.0, 1.0))
		var cas := {"perso": c.duplicate(true), "vie": e.hp, "type": type, "variante": m.variant, "vie_m": m.hp, "attaque": i % 2 == 0, "etats": _etats(e, m.id), "etats_m": _etats(m, e.id)}
		if h.randf() < 0.3:
			e.buffs["impregnation"] = [h.randf_range(0.1, 0.8), w.time + 50.0, e.id, ELEMENTS[h.randi_range(1, 4)]]
			cas["etats"] = _dire_etats(e, w.time)
		cas["tirages"] = _tirages(i + 1)
		w.fx = []
		if cas["attaque"]:
			var magie := i % 4 == 0
			cas["coup"] = [0.0 if magie else float(e.st["phys"]) * h.randf_range(0.5, 3.0), (float(e.st["mag"]) + 20.0) * h.randf_range(0.5, 3.0) if magie else 0.0, 0.4 if i % 6 == 0 else 0.0, ELEMENTS[h.randi_range(0, 4)] if magie else ""]
			w._skill_hit(e, m, cas["coup"][0], cas["coup"][1], cas["coup"][2], cas["coup"][3])
		else:
			var st := w.stats_of(m)
			cas["coup"] = [st["phys"], st["mag"], 0.0, ""]
			w._hit(m, e, st["phys"], st["mag"])
		cas["apres"] = {"vie": e.hp, "vie_m": m.hp, "etats": _dire_etats(e, w.time), "etats_m": _dire_etats(m, w.time), "cheval": c.get("a_cheval", {}).get("vie", 0.0), "effets": _effets(), "mort": e.dead, "mort_m": m.dead,
			"cible": m.target == e.id, "progres": _progres(c)}
		l.append(cas)
		w._remove(m)
		w.leave(e.cid)
	out["coups"] = l


func _victoires() -> void:
	var l := []
	for i in 900:
		var niveau := h.randi_range(1, 100)
		var e := _perso("epee", niveau, true)
		var c: Dictionary = w.chars[e.cid]
		if niveau == 100 or i % 40 == 0:
			c["niveau"] = 100
			c["niveaux_plus"] = h.randi_range(0, 5)
		c["xp"] = int(RpgData.xp_need(RpgData.niveau_vu(c)) * h.randf())
		c["sp_part"] = h.randf()
		c["maitrises"] = {"epee": maxi(0, int(c["niveau"]) - h.randi_range(0, 12)), "feu": h.randi_range(0, int(c["niveau"]))}
		w._derive(e)
		e.hp = 5.0
		var proches := RpgData.section("monstres").keys().filter(func(k: String) -> bool: return i % 3 == 0 or absi(int(RpgData.monster(k)["niveau"]) - niveau) < 14)
		var type: String = proches[h.randi_range(0, proches.size() - 1)]
		var m := _monstre(type, "unique" if RpgData.monster(type).get("unique", false) else ["normal", "champion", "geant"][h.randi_range(0, 2)], lieu)
		m.dmg_by = {e.id: h.randf_range(1.0, 500.0)}
		if i % 2 == 0:
			m.dmg_by[987654321] = h.randf_range(1.0, 500.0)
		var cas := {"perso": c.duplicate(true), "type": type, "variante": m.variant, "part": [m.dmg_by[e.id], m.dmg_by.get(987654321, 0.0)]}
		w.fx = []
		w.logs[e.cid] = []
		w._die(m, e)
		cas["apres"] = _progres(c)
		cas["vie"] = e.hp
		cas["vie_max"] = e.hp_max
		cas["effets"] = _effets()
		cas["messages"] = w.logs[e.cid].map(func(x: Array) -> String: return x[1])
		w._die(e, null)
		cas["mort"] = _progres(c)
		l.append(cas)
		w._remove(m)
		w.leave(e.cid)
	out["victoires"] = l


func _competences() -> void:
	w.noter_coups = true
	var l := []
	var sids := RpgData.section("competences")
	for sid: String in sids:
		var d: Dictionary = sids[sid]
		if d["type"] == "passif":
			continue
		var armes: Array = RpgData.section("arbres")[d["arbre"]]["armes"]
		for i in 8:
			var ami: bool = d["type"] in ["buff", "soin"] and i & 4 != 0
			if i & 4 != 0 and not ami and armes.size() < 2:
				continue
			var arme: String = armes[(i >> 2) % armes.size()] if not armes.is_empty() else ["baton", "epee", "sceptre", "arc"][i % 4]
			var e := _perso(arme, 60, true)
			var c: Dictionary = w.chars[e.cid]
			var rang := 1 if i & 1 == 0 else int(d["rangs"])
			c["competences"] = {sid: rang}
			c["maitrises"] = {d["arbre"]: 55}
			w._derive(e)
			e.hp = e.hp_max * 0.3
			var lui := _perso("epee", 50, true)
			lui.hp = lui.hp_max * 0.2
			lui.pos = lieu + Vector2(-50, 0)
			if i & 2 != 0:
				w.vue_3d[e.cid] = true
			var loin := w.skill_range(e, sid) * 0.8
			var gens: Array = [e, lui]
			for p: Vector2 in [Vector2(loin, 0), Vector2(loin + 40, 30), Vector2(loin - 30, 60), Vector2(loin + 100, -50), Vector2(loin + 230, 10), Vector2(-60, -40)]:
				gens.append(_monstre("roi_gloubi", "unique", lieu + p))
			var cas := {"perso": c.duplicate(true), "ami": lui_dit(lui), "s": sid, "3d": i & 2 != 0, "sur_ami": ami, "monstres": gens.slice(2).map(func(m: RpgWorld.Ent) -> Array: return [m.pos.x, m.pos.y]),
				"vie": e.hp, "vie_ami": lui.hp}
			var rangs := {}
			for k in gens.size():
				rangs[gens[k].id] = k
			w.coups = []
			w.fx = []
			var fx := []
			cas["t"] = w.time
			cas["pas"] = w._tick_n
			var mana := e.mp
			var t0 := -1.0
			var vus := []
			var refus: String = w.command(e.cid, {"k": "skill", "s": sid, "t": lui.id if ami else gens[2].id})
			for pas in 45:
				if t0 < 0.0 and e.mp < mana:
					t0 = w.time
					cas["mana"] = mana - e.mp
					cas["recharge"] = float(e.skill_cd[sid]) - t0
					cas["cool"] = e.cool
					cas["occupe"] = maxf(0.0, e.occupe - t0)
					cas["geste"] = e.geste.map(func(x: Variant) -> Variant: return rangs.get(x, x) if x is int and x != 0 else x)
					cas["dessin"] = e.action_skill
					cas["action"] = e.action
				for k in gens.size():
					for b: Array in _dire_etats(gens[k], t0):
						if not vus.any(func(v: Array) -> bool: return v[0] == k and v[1] == b[0]):
							vus.append([k] + b)
				w.step()
				fx.append_array(w.fx.filter(func(f: Dictionary) -> bool: return not fx.has(f)))
			cas["refus"] = refus
			cas["coups"] = w.coups.map(func(x: Array) -> Array: return [float(x[0]) - t0, rangs[x[1]]] + x.slice(2))
			cas["etats"] = vus
			cas["apres"] = [e.pos.x, e.pos.y, e.hp, lui.hp]
			cas["effets"] = fx.filter(func(f: Dictionary) -> bool: return f.has("skill") or f["k"] == "heal").map(func(f: Dictionary) -> Array:
				var s: Dictionary = f.get("skill", {})
				return [float(f["t"]) - t0, f["txt"], f["k"], f["x"], f["y"]] + ([s["id"], s["sid"], s["from"].x, s["from"].y, s["at"].x, s["at"].y, rangs.get(s["follow"], -1), s["links"].size(), f.get("cale", false)] if not s.is_empty() else []))
			l.append(cas)
			for m: RpgWorld.Ent in gens.slice(2):
				w._remove(m)
			w.vue_3d.erase(e.cid)
			w.leave(e.cid)
			w.leave(lui.cid)
	out["competences"] = l
	w.noter_coups = false


func lui_dit(e: RpgWorld.Ent) -> Dictionary:
	return (w.chars[e.cid] as Dictionary).duplicate(true)


func _monstres() -> void:
	w.noter_coups = true
	w.figes = false
	var l := []
	var especes := RpgData.section("monstres")
	for type: String in especes:
		var d: Dictionary = especes[type]
		for variant: String in (["unique"] if d.get("unique", false) else (["normal", "champion", "geant"] if l.size() % 5 == 0 else ["normal"])):
			var cas := {"type": type, "variante": variant}
			for en_3d: bool in [false, true]:
				# il frappe, sans bouger ; ralenti pour la moitié d'entre eux
				var e := _perso("epee", 50, true)
				cas["perso"] = lui_dit(e)
				if en_3d:
					w.vue_3d[e.cid] = true
				var m := _monstre(type, variant, lieu + Vector2((float(d["portee"]) + 14.0) * 0.9, 0))
				m.target = e.id
				if l.size() % 2 == 0:
					m.buffs["vitesse"] = [-0.4, w.time + 100.0]
				var t0 := w.time
				cas["t_3d" if en_3d else "t"] = t0
				w.coups = []
				for pas in 60:
					w.step()
				cas["coups_3d" if en_3d else "coups"] = w.coups.map(func(x: Array) -> Array: return [float(x[0]) - t0, x[2], x[3]])
				w._remove(m)
				w.vue_3d.erase(e.cid)
				w.leave(e.cid)
			var e := _perso("epee", 50, true)
			# il voit le joueur, ou non
			var vus := []
			for part: float in [0.9, 1.1]:
				var m := _monstre(type, variant, lieu + Vector2(0, float(d["detection"]) * part + 1.0))
				w.step()
				vus.append(m.target == e.id)
				w._remove(m)
			cas["voit"] = vus
			# il court vers lui, puis rentre chez lui
			var m := _monstre(type, variant, lieu + Vector2(-390, 170))
			m.target = e.id
			var places := []
			for pas in 30:
				w.step()
				if pas % 5 == 4:
					places.append([m.pos.x, m.pos.y, m.facing])
			m.home = m.pos + Vector2(530, 0)
			m.hp = m.hp_max * 0.4
			m.dmg_by = {e.id: 5.0}
			for pas in 100:
				w.step()
				if pas % 5 == 4:
					places.append([m.pos.x, m.pos.y, m.hp])
			cas["places"] = places
			cas["fini"] = [m.dmg_by.is_empty(), m.target == e.id]
			w._remove(m)
			w.leave(e.cid)
			l.append(cas)
	out["monstres"] = l


## Apprendre, boire, se soigner, souffrir du poison, être gelé en plein geste, appeler sa bande.
func _divers() -> void:
	w.figes = true
	var savoir := []
	var sids := RpgData.section("competences").keys()
	var arbres := RpgData.section("arbres").keys()
	for i in 120:
		var e := _perso("epee", h.randi_range(1, 100), true)
		var c: Dictionary = w.chars[e.cid]
		c["sp"] = h.randi_range(0, 60000)
		for a: String in arbres:
			c["maitrises"][a] = h.randi_range(0, mini(int(c["niveau"]), 40))
		var cas := {"perso": c.duplicate(true), "ordres": [], "messages": []}
		w.logs[e.cid] = []
		for k in 60:
			var o := {"k": "learn", "s": sids[h.randi_range(0, sids.size() - 1)]} if k % 3 != 0 else {"k": "mastery_up", "a": arbres[h.randi_range(0, arbres.size() - 1)]}
			if k == 59:
				o = {"k": "learn", "s": "rien"}
			cas["ordres"].append(o)
			w.command(e.cid, o)
		cas["messages"] = w.logs[e.cid].map(func(x: Array) -> Array: return [x[1], x[2]])
		cas["apres"] = [c["sp"], c["maitrises"], c["competences"]]
		savoir.append(cas)
		w.leave(e.cid)
	out["savoir"] = savoir

	var potions := RpgData.section("objets").keys().filter(func(k: String) -> bool: return RpgData.item(k).get("type", "") in ["potion", "pilule"])
	var sac := []
	for i in 200:
		var e := _perso("epee", h.randi_range(20, 90), true)
		var c: Dictionary = w.chars[e.cid]
		c["inv"][3] = {"id": potions[i % potions.size()], "q": h.randi_range(1, 3), "uid": 9000 + i}
		e.hp = e.hp_max * h.randf()
		e.mp = e.mp_max * h.randf()
		var cas := {"perso": c.duplicate(true), "vie": e.hp, "mana": e.mp, "etats": []}
		for k: String in ["gel", "etourdi", "brulure", "choc", "vitesse", "poison", "phys"]:
			if h.randf() < 0.4:
				e.buffs[k] = [-0.3 if k == "vitesse" else 0.2, w.time + 6.0, 0, "feu", h.randi_range(1, 100)]
				cas["etats"].append([k, e.buffs[k][0], 6.0, "", e.buffs[k][4]])
		w.fx = []
		w.logs[e.cid] = []
		w.command(e.cid, {"k": "use", "i": 3})
		w.command(e.cid, {"k": "use", "i": 3})
		w.command(e.cid, {"k": "use", "i": 4})
		var o: Variant = c["inv"][3]
		cas["apres"] = {"vie": e.hp, "mana": e.mp, "reste": 0 if o == null else o["q"], "etats": _dire_etats(e, w.time), "effets": _effets(), "messages": w.logs[e.cid].map(func(x: Array) -> Array: return [x[1], x[2]])}
		sac.append(cas)
		w.leave(e.cid)
	out["sac"] = sac

	var poison := []
	for i in 100:
		var e := _perso("epee", h.randi_range(1, 100), true)
		var type := _type()
		var m := _monstre(type, "unique" if RpgData.monster(type).get("unique", false) else "champion", lieu + Vector2(60, 0))
		m.hp = m.hp_max * h.randf_range(0.02, 1.0)
		var cas := {"perso": lui_dit(e), "type": type, "variante": m.variant, "vie_m": m.hp, "t": w.time, "pas": w._tick_n}
		m.buffs = {"poison": [h.randf_range(0.01, 0.1), w.time + 3.3, e.id], "brulure": [float(h.randi_range(1, 30)), w.time + 2.1, e.id]}
		e.buffs = {"poison": [h.randf_range(0.01, 0.3), w.time + 3.3, m.id], "brulure": [float(h.randi_range(1, 300)), w.time + 2.1, m.id], "regen": [0.04, w.time + 4.0]}
		cas["etats"] = _dire_etats(e, w.time)
		cas["etats_m"] = _dire_etats(m, w.time)
		var vies := []
		for pas in 45:
			w.step()
			vies.append([e.hp, m.hp, m.dead])
		cas["vies"] = vies
		cas["apres"] = _progres(w.chars[e.cid])
		poison.append(cas)
		w._remove(m)
		w.leave(e.cid)
	out["poison"] = poison

	w.noter_coups = true
	var gels := []
	for sid: String in sids:
		var d := RpgData.skill(sid)
		if d["type"] in ["passif", "buff", "soin"]:
			continue
		var armes: Array = RpgData.section("arbres")[d["arbre"]]["armes"]
		for quand: int in [1, 3, 6]:
			var e := _perso("baton" if armes.is_empty() else armes[0], 60, true)
			w.chars[e.cid].merge({"competences": {sid: 1}, "maitrises": {d["arbre"]: 55}}, true)
			w._derive(e)
			w.vue_3d[e.cid] = true
			var m := _monstre("roi_gloubi", "unique", lieu + Vector2(w.skill_range(e, sid) * 0.7, 0))
			var cas := {"perso": lui_dit(e), "s": sid, "quand": quand, "m": [m.pos.x, m.pos.y], "t": w.time}
			w.coups = []
			w.command(e.cid, {"k": "skill", "s": sid, "t": m.id})
			w.command(e.cid, {"k": "skill", "s": sid, "t": m.id})
			for pas in 50:
				w.step()
				if pas == 0:
					w.command(e.cid, {"k": "attack", "t": m.id})
				if pas == quand:
					e.buffs["gel"] = [1.0, w.time + 1.25, m.id]
			cas["coups"] = w.coups.map(func(x: Array) -> Array: return [float(x[0]) - float(cas["t"]), x[2], x[3]])
			gels.append(cas)
			w._remove(m)
			w.vue_3d.erase(e.cid)
			w.leave(e.cid)
	out["gels"] = gels
	w.noter_coups = false

	var bandes := []
	for i in 60:
		var e := _perso("epee", 50, true)
		var type := _type()
		while RpgData.monster(type)["comportement"] != ("collectif" if i % 3 != 0 else "agressif"):
			type = _type()
		var places := range(6).map(func(k: int) -> Array: return [lieu.x + 60.0 + (0.0 if k == 0 else h.randf_range(-330, 330)), lieu.y + (0.0 if k == 0 else h.randf_range(-330, 330))])
		var l := places.map(func(p: Array) -> RpgWorld.Ent: return _monstre(type, "normal", Vector2(p[0], p[1])))
		w._call_pack(l[0], e)
		bandes.append({"type": type, "perso": lui_dit(e), "places": places, "viennent": l.map(func(m: RpgWorld.Ent) -> bool: return m.target == e.id)})
		for m: RpgWorld.Ent in l:
			w._remove(m)
		w.leave(e.cid)
	out["bandes"] = bandes
