-- Opt in only in this server build. Never spawn a second set of actors.
return {
    abi = 2,
    info = { name = "ORPHEUS Native Squad", version = "5.0.0", author = "local" },
    rules = { friendly_fire = false },
    on_room_start = function(ctx, world)
        return {{kind="set_room_rule", key="native_squad", value=1}}
    end,
}
