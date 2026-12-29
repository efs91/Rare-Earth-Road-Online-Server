extends SceneTree
## Écrit regles/briques.json : la forme de chaque brique, ses cases et ses menus, d'après BlockDefs. Le serveur Rust n'en garde aucune copie à la main.

const BlockDefs := preload("res://scripts/core/block_defs.gd")


func _init() -> void:
	var ou := OS.get_cmdline_user_args()[0]
	var blocs := {}
	for t in BlockDefs.DEFS:
		var d: Dictionary = BlockDefs.DEFS[t]
		blocs[t] = {"forme": BlockDefs.shape_of(t), "texte": d["text"], "cases": d["p"]}
	var valeurs := {}
	for t in BlockDefs.REPORTERS:
		var d: Dictionary = BlockDefs.REPORTERS[t]
		valeurs[t] = {"forme": d["shape"], "texte": d["text"], "cases": d["k"]}
	var out := {"blocs": blocs, "valeurs": valeurs, "menus": BlockDefs.CHOICES, "defauts": BlockDefs.REP_DEFAULTS, "niveaux": BlockDefs.LEVEL_CATS.keys(),
		"quoi": BlockDefs.WHAT_OPTIONS, "zones": BlockDefs.ZONE_OPTIONS, "interdits": BlockDefs.BUILTIN_VARS, "listes": BlockDefs.BUILTIN_LISTS}
	var f := FileAccess.open(ou.path_join("briques.json"), FileAccess.WRITE)
	f.store_string(JSON.stringify(out, "", false))
	f.close()
	print("briques.json : %d briques, %d valeurs, %d menus" % [blocs.size(), valeurs.size(), out["menus"].size()])
	quit()
