//! Types moved out of `iyakki_agent::lemonadecomputetools` (F-SPLIT-03, scripted by dist/split/move_types.py); the agent re-exports them.



pub const PROMPT_RULE: &str = "\nLEMONADE COMPUTE: lemonade_compute_status says whether Lemonade runs on the GPU (the default) or the CPU. lemonade_compute_set changes it (compute = gpu or cpu); it asks the person, and Lemonade restarts. LEMONADE MEMORY: lemonade_memory_status says which models Lemonade holds in memory, where each lives (on the GPU or in RAM) and after how long an unused model is unloaded. lemonade_keep_loaded_set changes that time (keep = 2, 5, 15 minutes or always) and lemonade_unload_now frees the memory at once; both ask the person. An unloaded model loads again by itself on its next use.";
