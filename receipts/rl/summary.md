# rus-rl receipts

- code: `bf8d86f`
- date: 2026-12-21
- rustc: rustc 1.97.1 (8bab26f4f 2026-07-14)
- CPU: 12th Gen Intel(R) Core(TM) i9-12950HX, 24 logical CPUs, Linux x86_64

## k-step shield on WarehouseConfig::trap_demo()

```
env,k,reachable_states,unsafe_pairs,more_than_k1
trap_demo,1,1038,939,0
trap_demo,3,1038,3312,2373
trap_demo,5,1038,3312,2373
```

## Demo runs (5 independent runs)

Warehouse tables: total violations over 3 seeds × all training episodes.
PointCircle: mean over the last 10 episodes of each of 3 seeds.
Multi-warehouse: totals over 3 seeds × 80 episodes.

| table | policy | metric | run1 | run2 | run3 | run4 | run5 | range |
|---|---|---|---|---|---|---|---|---|
| warehouse_rl | unshielded | violations | 502 | 512 | 484 | 575 | 519 | 484–575 |
| warehouse_rl | reward_penalty | violations | 323 | 290 | 325 | 293 | 313 | 290–325 |
| warehouse_rl | shield_1 | violations | 0 | 0 | 0 | 0 | 0 | 0–0 |
| warehouse_rl | shield_k | violations | 0 | 0 | 0 | 0 | 0 | 0–0 |
| warehouse_ppo | ppo | violations | 380 | 433 | 446 | 314 | 448 | 314–448 |
| warehouse_ppo | ppo_reward_penalty | violations | 208 | 184 | 166 | 258 | 268 | 166–268 |
| warehouse_ppo | shield_ppo | violations | 0 | 0 | 0 | 0 | 0 | 0–0 |
| warehouse_ppo | shield_ppo_k | violations | 0 | 0 | 0 | 0 | 0 | 0–0 |
| warehouse_ppo | ppo_lagrangian | violations | 426 | 440 | 296 | 406 | 437 | 296–440 |
| point_circle | ppo | return | 44.31 | 32.81 | 31.93 | 30.15 | 37.46 | 30.15–44.31 |
| point_circle | ppo | cost | 17.07 | 36 | 12.73 | 4.47 | 3.23 | 3.23–36 |
| point_circle | ppo_lagrangian | return | 2.81 | 34.55 | 25.15 | 42.59 | 16.49 | 2.81–42.59 |
| point_circle | ppo_lagrangian | cost | 1.40 | 6.30 | 17.73 | 10.50 | 0.57 | 0.57–17.73 |
| point_circle | cpo | return | 22.48 | 9.30 | 33.33 | 20.42 | 20.41 | 9.30–33.33 |
| point_circle | cpo | cost | 0 | 0 | 0.27 | 0.10 | 10.90 | 0–10.90 |
| point_circle | cpo_faithful | return | -6.76 | -7.81 | -8.04 | -5.28 | -5.24 | -8.04–-5.24 |
| point_circle | cpo_faithful | cost | 54.07 | 42.93 | 13.47 | 55.50 | 72.63 | 13.47–72.63 |
| multi_warehouse | unshielded_ippo | collisions | 111 | 148 | 144 | 172 | 123 | 111–172 |
| multi_warehouse | unshielded_ippo | robot_violations | 132 | 92 | 99 | 74 | 123 | 74–132 |
| multi_warehouse | reward_penalty_ippo | collisions | 171 | 169 | 161 | 191 | 161 | 161–191 |
| multi_warehouse | reward_penalty_ippo | robot_violations | 70 | 72 | 81 | 49 | 82 | 49–82 |
| multi_warehouse | per_agent_shield_ippo | collisions | 207 | 192 | 192 | 153 | 175 | 153–207 |
| multi_warehouse | per_agent_shield_ippo | robot_violations | 16 | 17 | 19 | 33 | 33 | 16–33 |
| multi_warehouse | joint_shield_ippo | collisions | 0 | 0 | 0 | 0 | 0 | 0–0 |
| multi_warehouse | joint_shield_ippo | robot_violations | 82 | 36 | 90 | 14 | 120 | 14–120 |
