extends SceneTree
## Écrit la carte du monde principal pour le serveur Rust. À relancer après chaque changement de carte : exporter-carte.bat
##   terrain.bin.gz : quatre couches : le sol et les zones de ville (un octet par case), puis le climat et les grands obstacles (un octet par bloc de 4 × 4 cases)
##   carte.json     : tailles, places des PNJ, zones de monstres, lieux, sections de regles.json changées par la carte ("propre"),
##                    et les empreintes pour vérifier la lecture
##   atlas.png      : la carte dessinée, envoyée aux jeux

const SAUT := 4


func _initialize() -> void:
	var dossier: String = OS.get_cmdline_user_args()[0]
	var w: RpgWorld = load("res://scripts/rpg/monde_routes.gd").new()
	w.vm = RpgVM.new(w)
	w.setup()
	var climat := PackedByteArray()
	climat.resize((w.w / SAUT) * (w.h / SAUT))
	var obstacles := climat.duplicate()   # montagnes, lacs et forêts à contourner dans les longs trajets
	for y in w.h / SAUT:
		for x in w.w / SAUT:
			climat[y * (w.w / SAUT) + x] = w._biome(x, y)
			obstacles[y * (w.w / SAUT) + x] = int(w.navigation.is_point_solid(Vector2i(x, y)))
	var tout := w.terr.duplicate()
	tout.append_array(w.town_of)
	tout.append_array(climat)
	tout.append_array(obstacles)
	_ecrire(dossier + "/terrain.bin.gz", tout.compress(FileAccess.COMPRESSION_GZIP))
	_ecrire(dossier + "/atlas.png", w.atlas_png)

	var pnj := {}
	for id in w.npc_ids:
		var e: RpgWorld.Ent = w.ents[w.npc_ids[id]]
		pnj[id] = [e.pos.x, e.pos.y]
	# Le reste de regles.json n'est pas recopié : le serveur lit regles.json lui-même.
	var propre := {}
	for k in w.layout:
		if w.layout[k] != RpgData.rules().get(k):
			propre[k] = w.layout[k]
	var zones: Array = []
	for z: Dictionary in w.zones:
		var copie := z.duplicate()
		copie.erase("vivants")   # état du moment, pas de la carte
		zones.append(copie)
	var infos := {"largeur": w.w, "hauteur": w.h, "tuile": w.tile, "secteur": w.sector, "saut_climat": SAUT,
		"carte": w.MAP_ID, "graine": w.population_seed, "propre": propre, "zones": zones, "zones_plein_air": w.outdoor_zones,
		"points_calmes": w.quiet_points, "points_pnj": w.npc_points, "pnj": pnj, "lieux": w.lieux,
		"donjons": [w.HEART, w.ARCHIVES], "verif": _verif(w, climat, obstacles)}
	_ecrire(dossier + "/carte.json", JSON.stringify(_simple(infos), "", true, true).to_utf8_buffer())
	print("Carte écrite : %d x %d cases, %d zones, %d PNJ" % [w.w, w.h, w.zones.size(), pnj.size()])
	quit()


func _ecrire(chemin: String, octets: PackedByteArray) -> void:
	var f := FileAccess.open(chemin, FileAccess.WRITE)
	if f == null:
		printerr("Impossible d'écrire ", chemin)
		quit(1)
		return
	f.store_buffer(octets)
	f.close()


static func _sha(octets: PackedByteArray) -> String:
	var c := HashingContext.new()
	c.start(HashingContext.HASH_SHA256)
	c.update(octets)
	return c.finish().hex_encode()


## Ce que répond Godot, pour que Rust prouve qu'il répond pareil.
func _verif(w: RpgWorld, climat: PackedByteArray, obstacles: PackedByteArray) -> Dictionary:
	var secteurs := HashingContext.new()
	secteurs.start(HashingContext.HASH_SHA256)
	for sy in ceili(float(w.h) / w.sector):
		for sx in ceili(float(w.w) / w.sector):
			secteurs.update(w.sector_data(sx, sy))
	var passages := PackedByteArray()
	for i in 300000:
		var c := Vector2i((i * 7919 + 13) % (w.w + 40) - 20, (i * 104729 + 7) % (w.h + 40) - 20)   # un peu hors de la carte aussi
		passages.append(int(w.passable(c)) | int(w.passable(c, true)) << 1)
	return {"sol": _sha(w.terr), "villes": _sha(w.town_of), "climat": _sha(climat), "obstacles": _sha(obstacles), "secteurs": secteurs.finish().hex_encode(),
		"passages": _sha(passages)}


## JSON ne connaît ni les Vector2 ni les tableaux compacts.
func _simple(v: Variant) -> Variant:
	match typeof(v):
		TYPE_VECTOR2, TYPE_VECTOR2I:
			return [v.x, v.y]
		TYPE_RECT2, TYPE_RECT2I:
			return [v.position.x, v.position.y, v.size.x, v.size.y]
		TYPE_COLOR:
			return "#" + v.to_html(false)
		TYPE_DICTIONARY:
			var d := {}
			for k in v:
				d[str(k)] = _simple(v[k])
			return d
		TYPE_ARRAY, TYPE_PACKED_VECTOR2_ARRAY, TYPE_PACKED_INT32_ARRAY, TYPE_PACKED_INT64_ARRAY, TYPE_PACKED_FLOAT32_ARRAY, TYPE_PACKED_STRING_ARRAY, TYPE_PACKED_BYTE_ARRAY:
			var a: Array = []
			for x in v:
				a.append(_simple(x))
			return a
		TYPE_NIL, TYPE_BOOL, TYPE_INT, TYPE_FLOAT, TYPE_STRING:
			return v
		TYPE_STRING_NAME:
			return str(v)
	push_error("Type inconnu dans la carte : %s" % type_string(typeof(v)))
	return null
