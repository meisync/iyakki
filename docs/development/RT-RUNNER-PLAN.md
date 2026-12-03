# Plan: a time-sensitive micro-job runner (1, 2, 5, 10 ms jobs), for the Raspberry Pi and in general

**For:** the owner and whoever builds it. **You will get:** what is asked, what Linux can and cannot promise, the design, the slices, and the decisions that are the owner's.

## What is asked (owner, 2026-11-26)

A runner for **micro jobs with priorities and time limits**: jobs that must run every 1, 2, 5 or 10 ms, on the Raspberry Pi and on other machines too. A job can be a **small workflow**.

## What Linux can promise (stated first, because it decides the design)

* A normal Linux kernel gives **no hard guarantee**: a 1 ms job usually runs on time, but a rare delay of several ms happens (a page fault, a lock, an interrupt storm, power saving). With **PREEMPT_RT** (in the mainline kernel since 6.12; the images carry 6.12) plus a **core kept for the jobs**, delays of tens of microseconds are normal and a few hundred microseconds in the worst case on a Pi 5. That makes 1 ms jobs realistic on a Pi 5; 100 µs is not promised.
* The Pi 5's header sits behind the RP1 chip on PCIe, so one pin access costs a few microseconds and has jitter of its own. I2C and SPI transfers are slower still (an I2C read is 100 µs to several ms): they cannot be inside a 1 ms job body; they run in a slower job and hand the value over.
* So the runner **never claims "hard real time"** on a machine it has not measured. It measures, shows the real worst case, and says which class the machine reached: **hard** (RT kernel, reserved core, measured), **firm** (normal kernel, reserved core) or **best effort** (anything else, for example a VM).

## Design

1. **A runner in the core, one crate `iyakki-rt`** (no dependencies, direct syscalls). It runs in its own thread(s) with `SCHED_FIFO`, pinned to the reserved core, memory locked (`mlockall`), all memory taken before the first job, no allocation, no file or network call and no lock shared with ordinary code on the hot path. Time comes from `clock_nanosleep(CLOCK_MONOTONIC, TIMER_ABSTIME)`, so a late wake-up does not shift the next period.
2. **Jobs.** A job has a name, a period (1, 2, 5, 10 ms or any multiple of a base tick), a **priority**, a **deadline** (default the period), a **budget** (the most run time it may take) and an **overrun policy**: skip the next run, run late once, or stop the job and raise an alert. Priorities decide who runs first when two jobs are due at once (rate-monotonic by default: the shorter period wins; the owner may set it).
3. **Admission.** Before a job set starts, the runner checks it can fit: the sum of budget over period must stay under the bound (rate-monotonic bound, or exact response-time analysis for the small sets expected here). A set that cannot fit is refused with the reason, never started and hoped for. A budget is **measured, not guessed**: a dry run on the machine records the longest run of each job.
4. **A job is a micro-workflow**: a small fixed graph of **primitive nodes** known to be bounded: read a line, write a line, read an analog or counter value held by a slower job, compare, add, scale, a small state (counter, latch, filter, PID step), set a PWM duty, send a CAN frame from a preallocated mailbox, emit an event. The graph is compiled once into a flat array (no heap, no recursion, no loops without a bound), using the safe expression language already in `iyakki-flow` (F-FLOW-03) limited to its numeric part. Nodes that wait or can block (HTTP, files, AI, I2C) are **not allowed** in a micro job; a slower normal flow does those things and talks to the micro job through a small lock-free mailbox (values in, events out). The normal flow engine stays as it is.
5. **Triggers.** Periodic, or **started by an edge** (a GPIO interrupt from F-GPIO-02, a CAN frame from F-CAN-02) with the measured latency from the edge to the first node recorded. An edge-started job has a minimum gap (rate limit) so a noisy line cannot starve the others.
6. **Measurement always on.** Per job: runs, late starts (histogram of the wake-up latency, 1 µs buckets to 10 ms), the longest run, deadline misses, overruns; shown in the app and returned by a chat tool. A built-in probe (`iyakki rt-probe`, like `cyclictest` but in house) measures the machine's base jitter without any job, for 60 s or more, so the class (hard, firm, best effort) is a measured fact.
7. **Safety.** Output lines get a **fail-safe state** the person sets (what a pin or PWM does if the job stops, misses or the runner dies; a watchdog thread forces it). Starting a job set that drives outputs asks (a late job can move a motor). A job set runs under the account that created it. Everything is in the audit log. The runner never raises the priority of anything outside its own threads and never touches the scheduler of the rest of the system.
8. **Kernel and boot.** The reserved core is given by the kernel line (`isolcpus=3 nohz_full=3 rcu_nocbs=3 irqaffinity=0-2`) from a boot menu entry "Real-time" (the loader already writes the entries; F-BOOT-43). PREEMPT_RT cannot be switched on at run time: the Pi 5 kernel is built with `CONFIG_PREEMPT_RT=y` (owner decision below). Power saving that adds wake-up delay (deep CPU idle states, frequency scaling) is turned off on the reserved core while the runner is on.
9. **In general.** The same crate runs on x86 (the Macs, the Lenovo, a VM): the class is lower there unless the kernel is RT and a core is reserved; a plain machine gets "best effort" labelled in the page, and 10 ms jobs are fine on it.

## Slices

| Slice | Content | Test |
| --- | --- | --- |
| R0 | `iyakki rt-probe`: the wake-up latency histogram, no jobs; the class is derived from it | QEMU (best effort), then the Pi 5 on the current kernel: **the baseline before any RT kernel work** |
| R1 | the scheduler core with a **fake clock**: periods, priorities, deadlines, budgets, overrun policies, admission (rate-monotonic and response-time), the statistics; thousands of simulated runs | unit tests only, no board |
| R2 | the micro-workflow compiler and the bounded primitive nodes; the mailbox to a normal flow | fake tests, plus the same job run by the real runner in QEMU |
| R3 | the real runner thread (`SCHED_FIFO`, pinning, `mlockall`, absolute sleeps), the watchdog and fail-safe outputs, GPIO and CAN nodes and edge triggers | the Pi 5: an LED toggled every 1 ms, scope or logic analyser if the owner has one; an edge-to-output latency |
| R4 | the RT kernel build and the boot entry "Real-time", the app page (jobs, live histogram, class, alerts) and chat tools (`rt_status`, `rt_job_add` asks, `rt_job_stop`) | the Pi 5 with PREEMPT_RT, 10 minutes and 1 hour soak, worst case recorded |

R0 and R1 come first and need no hardware change: R0 tells us what the Pi 5 does today, R1 is the part that is mostly logic. The RT kernel (R4) is built only if R0 shows the ordinary kernel is not enough; a quick PREEMPT_RT test kernel can run R0 again to compare.

## What a measure on a scope will show

A 1 ms toggle on a Pi 5 under PREEMPT_RT with a reserved core: edges at 1 ms with a few tens of microseconds of jitter is the expected result; if the worst case in the app says more than 200 µs, the page says so and marks the 1 ms job "firm", not "hard".

## Decisions for the owner

1. **PREEMPT_RT in the Pi 5 kernel always**, or a second "RT" kernel entry? One kernel is simpler; PREEMPT_RT costs a little throughput (a few percent) and nothing visible to the desktop. My recommendation: always on for the Pi 5, off for the PC images until measured.
2. Is a **reserved core** acceptable? On a 4-core Pi 5 the system keeps three. Recommended: yes, only while the "Real-time" entry is booted or a job set is running.
3. Hardware for the test: a **logic analyser or oscilloscope** shows the truth; without one the runner's own histogram is the only evidence (a software loopback: output pin wired to an input pin, the runner timestamps both).

## Not in this plan

Microsecond jobs, hard guarantees on a non-RT kernel or in a VM, running vendor motor libraries inside a micro job, EtherCAT (a later row if wanted), FPGA offload on the KV260 (its programmable logic is the right place for sub-100 µs work; a separate plan).
