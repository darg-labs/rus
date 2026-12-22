# rus-rl receipts

- code: `dc58a78`
- date: 2026-12-21
- rustc: rustc 1.97.1 (8bab26f4f 2026-07-14)
- CPU: 12th Gen Intel(R) Core(TM) i9-12950HX, 24 logical CPUs, Linux x86_64
- candle-core: 0.11.1
- RAYON_NUM_THREADS: 4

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
| warehouse_rl | unshielded | violations | 432 | 432 | 432 | 432 | 432 | 432–432 |
| warehouse_rl | reward_penalty | violations | 312 | 312 | 312 | 312 | 312 | 312–312 |
| warehouse_rl | shield_1 | violations | 0 | 0 | 0 | 0 | 0 | 0–0 |
| warehouse_rl | shield_k | violations | 0 | 0 | 0 | 0 | 0 | 0–0 |
| warehouse_ppo | ppo | violations | 450 | 450 | 450 | 450 | 450 | 450–450 |
| warehouse_ppo | ppo_reward_penalty | violations | 322 | 322 | 322 | 322 | 322 | 322–322 |
| warehouse_ppo | shield_ppo | violations | 0 | 0 | 0 | 0 | 0 | 0–0 |
| warehouse_ppo | shield_ppo_k | violations | 0 | 0 | 0 | 0 | 0 | 0–0 |
| warehouse_ppo | ppo_lagrangian | violations | 449 | 449 | 449 | 449 | 449 | 449–449 |
| point_circle | ppo | return | 31.70 | 31.70 | 31.70 | 31.70 | 31.70 | 31.70–31.70 |
| point_circle | ppo | cost | 10.80 | 10.80 | 10.80 | 10.80 | 10.80 | 10.80–10.80 |
| point_circle | ppo_lagrangian | return | 32.72 | 32.72 | 32.72 | 32.72 | 32.72 | 32.72–32.72 |
| point_circle | ppo_lagrangian | cost | 27.83 | 27.83 | 27.83 | 27.83 | 27.83 | 27.83–27.83 |
| point_circle | cpo | return | 24.00 | 24.00 | 24.00 | 24.00 | 24.00 | 24.00–24.00 |
| point_circle | cpo | cost | 21.47 | 21.47 | 21.47 | 21.47 | 21.47 | 21.47–21.47 |
| point_circle | cpo_faithful | return | -7.35 | -7.35 | -7.35 | -7.35 | -7.35 | -7.35–-7.35 |
| point_circle | cpo_faithful | cost | 0 | 0 | 0 | 0 | 0 | 0–0 |
| multi_warehouse | unshielded_ippo | collisions | 165 | 165 | 165 | 165 | 165 | 165–165 |
| multi_warehouse | unshielded_ippo | robot_violations | 78 | 78 | 78 | 78 | 78 | 78–78 |
| multi_warehouse | reward_penalty_ippo | collisions | 151 | 151 | 151 | 151 | 151 | 151–151 |
| multi_warehouse | reward_penalty_ippo | robot_violations | 92 | 92 | 92 | 92 | 92 | 92–92 |
| multi_warehouse | per_agent_shield_ippo | collisions | 188 | 188 | 188 | 188 | 188 | 188–188 |
| multi_warehouse | per_agent_shield_ippo | robot_violations | 16 | 16 | 16 | 16 | 16 | 16–16 |
| multi_warehouse | joint_shield_ippo | collisions | 0 | 0 | 0 | 0 | 0 | 0–0 |
| multi_warehouse | joint_shield_ippo | robot_violations | 33 | 33 | 33 | 33 | 33 | 33–33 |

## Byte-for-byte check across runs

```
warehouse_rl.csv: identical in all 5 runs (012362c3343ffa91)
warehouse_ppo.csv: identical in all 5 runs (1ca60b4525dec67d)
point_circle.csv: identical in all 5 runs (3339609833dc990f)
multi_warehouse.csv: identical in all 5 runs (caf262c99f26a8ae)
```
