(module
    (import "fps_v1" "tick_index" (func $tick (result i32)))
    (import "fps_v1" "set_ai_aggression" (func $set_ai_aggression (param i32)))

    (func (export "mod_tick")
        (if (i32.lt_u (i32.rem_u (call $tick) (i32.const 360)) (i32.const 180))
            (then (call $set_ai_aggression (i32.const 350)))
            (else (call $set_ai_aggression (i32.const 850)))))
)
