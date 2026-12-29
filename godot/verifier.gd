extends SceneTree
## Donne au serveur Rust de quoi vérifier ses calculs : les personnages de data/ entrés dans le vrai monde de Godot, des trajets et
## des noms. Écrit target/verif.json (jamais dans Git : il contient des personnages de joueurs). Voir verifier.bat (environ 2 minutes).


func _initialize() -> void:
	var args := OS.get_cmdline_user_args()
	var w: RpgWorld = load("res://scripts/rpg/monde_routes.gd").new()
	w.vm = RpgVM.new(w)
	w.setup()
	var out := {"persos": [], "chemins": [], "noms": [], "xp_need": range(1, 121).map(func(n: int) -> int: return RpgData.xp_need(n))}
	var regles := FileAccess.get_file_as_string(RpgData.PATH).replace("\r", "")
	var langue: Script = load("res://scripts/core/langue.gd")
	out["version"] = "%s-%s" % [regles.md5_text().left(10), ",".join(langue.codes()).md5_text().left(10)]
	for f in DirAccess.get_files_at(args[0]):
		if not f.ends_with(".json"):
			continue
		var c: Dictionary = JSON.parse_string(FileAccess.get_file_as_string(args[0] + "/" + f))
		var avant := c.duplicate(true)
		w.join(c)
		var e := w.pc(str(c["id"]))
		out["persos"].append({"avant": avant, "apres": c, "vie_max": e.hp_max, "mana_max": e.mp_max, "vitesse": e.speed, "st": e.st, "look": RpgWorld.look_of(c),
			"sans_place": (c["pos"] as Array).is_empty(), "barre": RpgWorld.hotbar_of(c), "reparation": w.repair_cost(e.cid), "niveau_vu": RpgData.niveau_vu(c),
			"briques": BlockDefs.BRIQUES.size() if c.get("briques", false) else BlockDefs.palier(c["quetes"])})
	var h := RandomNumberGenerator.new()
	h.seed = 12
	while out["chemins"].size() < 240:
		var a := Vector2(h.randf_range(0, w.w * w.tile), h.randf_range(0, w.h * w.tile))
		if out["chemins"].size() % 2 == 0:   # un sur deux près d'une ville : murs, ponts et maisons
			var v: Dictionary = w.map_section("villes").values()[h.randi_range(0, 6)]
			a = w._center(Vector2i(int(v["x"]) + h.randi_range(-70, 70), int(v["y"]) + h.randi_range(-70, 70)))
		var b := a + Vector2.from_angle(h.randf() * TAU) * h.randf_range(100, 1400)
		if out["chemins"].size() >= 200:   # à travers le monde
			b = Vector2(h.randf_range(0, w.w * w.tile), h.randf_range(0, w.h * w.tile))
		if not w.passable(w.tile_of(a)) or not w._in(Vector2i((b / w.tile).floor())):
			continue
		var ici := a
		var long := 0.0
		for i in 500:   # morceau par morceau, comme en marchant
			var pts := w.find_path(ici, b)
			for p: Vector2 in pts:
				long += ici.distance_to(p)
				ici = p
			if pts.is_empty() or ici.distance_to(b) < 4.0:
				break
		out["chemins"].append([a.x, a.y, b.x, b.y, long, ici.distance_to(b)])
	var filtre: Script = load("res://scripts/net/noms.gd")
	var mots: Array = ["Ben", "Constance", "Conn", "ÉLODIE", "xXDarkXx", "Jean-Luc", "42", "", "ß", "İstanbul", "Æther", "ＡＢＣ", "Léa 2", "l'ours"]
	for ligne in FileAccess.get_file_as_string("res://serveur/noms_interdits.txt").split("\n"):
		var mot := ligne.get_slice("#", 0).get_slice(":", 0).strip_edges()
		if mot != "" and not mot.begins_with("["):
			mots.append_array([mot, mot.to_upper(), mot + "s", "le" + mot, "Le" + mot.capitalize(), mot + "42", " ".join(mot.split("")), mot.replace("o", "0").replace("a", "@").replace("e", "3"), mot + "ance", "xX" + mot + "Xx",
				mot.left(2) + mot[mini(1, mot.length() - 1)].repeat(3) + mot.substr(2)])
	for mot: String in mots:
		out["noms"].append([mot, filtre.interdit(mot)])
	var s := FileAccess.open(args[1], FileAccess.WRITE)
	s.store_string(JSON.stringify(out, "", true, true))
	s.close()
	print("%d personnages, %d trajets, %d noms" % [out["persos"].size(), out["chemins"].size(), out["noms"].size()])
	quit()
