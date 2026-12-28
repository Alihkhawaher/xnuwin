// What a process looks like from outside: the process list (OP_PROC_LIST, for ps and top), task_info, task_threads and
// thread_info. xnuwin-server knows who a process is; its times, memory and thread states are what Windows measures
// (common/winproc.h). Included by server.c; the big lock is held.
#define MACPID(t) ((t)->mac_pid ? (t)->mac_pid : (t)->pid / 4)

static void proc_name(task *t, task *par) {            // its program's file name; a fork child's is its parent's
    const char *s = strrchr(t->path, '/');
    snprintf(t->comm, sizeof t->comm, "%s", t->path[0] ? (s ? s + 1 : t->path) : par ? par->comm : "");
}

// The live processes, or the one with this macOS pid. tasks has the newest first: after an execve (one pid, two Windows
// processes) that is the new image, and the old one, which only waits for it, is left out.
static uint8_t *proc_list(DWORD pid, uint32_t *len) {
    xw_proc *v = NULL;
    uint32_t n = 0, cap = 0;
    for (task *t = tasks; t; t = t->next) {
        if (t->dead || (pid && MACPID(t) != pid)) continue;
        uint32_t k = 0;
        while (k < n && v[k].pid != MACPID(t)) k++;
        if (k < n) continue;
        if (n == cap) v = realloc(v, sizeof *v * (cap = cap ? 2 * cap : pid ? 1 : 128));
        xw_proc *p = &v[n++];
        memset(p, 0, sizeof *p);
        p->winpid = t->pid; p->pid = MACPID(t); p->ppid = t->ppid;
        p->pgid = t->pgid ? t->pgid : p->pid; p->sid = t->sid;
        p->uid = t->uid; p->ruid = t->ruid_diff ? t->ruid : t->uid;
        p->tdev = t->tdev; p->start = t->start; p->nthreads = (uint32_t)t->nthreads;
        snprintf(p->comm, sizeof p->comm, "%s", t->comm);
        if (pid) break;
    }
    *len = n * (uint32_t)sizeof *v;
    return (uint8_t *)v;
}

// Threads: from one picture of the system, kept for half a second (ps and top ask about every thread in a row)
static const wp_proc *proc_picture(void) {
    static wp_proc *snap;
    static ULONGLONG at;
    if (!snap || GetTickCount64() - at > 500) { free(snap); snap = wp_snapshot(); at = GetTickCount64(); }
    return snap;
}

static void put_time(int32_t *w, uint64_t t100) {      // time_value_t: seconds, microseconds
    w[0] = (int32_t)(t100 / 10000000); w[1] = (int32_t)(t100 % 10000000 / 10);
}

// Windows's memory counters (VM_COUNTERS): with the virtual size, which GetProcessMemoryInfo leaves out
typedef struct { uint64_t peak_vsize, vsize; uint32_t faults, pad; uint64_t peak_rss, rss, quota[4], pagefile, peak_pagefile; } vmcounters;
static int task_memory(task *t, vmcounters *vm) {
    typedef LONG (NTAPI *query_t)(HANDLE, int, PVOID, ULONG, PULONG);
    static query_t query;
    if (!query) query = (query_t)(void *)GetProcAddress(GetModuleHandleA("ntdll.dll"), "NtQueryInformationProcess");
    memset(vm, 0, sizeof *vm);
    return query && t->proc && query(t->proc, 3 /* ProcessVmCounters */, vm, sizeof *vm, NULL) >= 0;
}

// task_info's flavors that measure: 0, or a Mach error (KERN_INVALID_ARGUMENT for one not known)
static int task_measure(task *t, int flavor, int32_t *out, uint32_t *cnt) {
    FILETIME c, e, k = { 0 }, u = { 0 };
    if (t->proc) GetProcessTimes(t->proc, &c, &e, &k, &u);
    uint64_t user = (uint64_t)u.dwHighDateTime << 32 | u.dwLowDateTime, sys = (uint64_t)k.dwHighDateTime << 32 | k.dwLowDateTime;
    vmcounters vm;
    switch (flavor) {
    case 3:                            // TASK_THREAD_TIMES_INFO: user and system time of its live threads
        // macOS adds this to the ended threads' time (in the two flavors below). Windows's times are of both, so all
        // of it is here and none there: the sum is right
        put_time(out, user); put_time(out + 2, sys);
        *cnt = 4;
        return 0;
    case 5: {                          // TASK_BASIC_INFO_64: suspend count, virtual, resident (u64), times, policy
        task_memory(t, &vm);
        memcpy(out + 1, &vm.vsize, 8); memcpy(out + 3, &vm.rss, 8);
        out[9] = 1;                    // POLICY_TIMESHARE
        *cnt = 10;
        return 0;
    }
    case 20: {                         // MACH_TASK_BASIC_INFO: virtual, resident, resident_max (u64), times, policy, suspend count
        task_memory(t, &vm);
        memcpy(out, &vm.vsize, 8); memcpy(out + 2, &vm.rss, 8); memcpy(out + 4, &vm.peak_rss, 8);
        out[10] = 1;
        *cnt = 12;
        return 0;
    }
    case 10: {                         // TASK_SCHED_TIMESHARE_INFO: max, base, current priority, depressed, its priority
        const wp_proc *w = wp_find(proc_picture(), t->pid);
        if (!w) return KERN_TERMINATED;
        out[0] = 15; out[1] = out[2] = w->base_prio; out[4] = -1;   // Windows's levels (8: normal)
        *cnt = 5;
        return 0;
    }
    }
    return KERN_INVALID_ARGUMENT;
}

// task_threads(task) -> its macOS threads' ports, those that run now
static kmsg *reply_threads(int id, task *t) {
    uint32_t size = 24 + 4 + OOL_DESC_SIZE + 8 + 4, n = (uint32_t)t->nthreads;
    kmsg *r = calloc(1, sizeof *r);
    r->size = size; r->data = calloc(1, size);
    mach_msg_header_t *h = (void *)r->data;
    h->msgh_bits = MACH_MSGH_BITS_COMPLEX; h->msgh_size = size; h->msgh_id = id + 100;
    *(uint32_t *)(r->data + 24) = 1;
    uint8_t *d = r->data + 28;         // the array's descriptor: address (the receiver's), copy, disposition, type, count
    d[9] = 1; d[10] = PORT_SEND; d[11] = MACH_MSG_OOL_PORTS_DESCRIPTOR;
    memcpy(d + 12, &n, 4);
    memcpy(d + OOL_DESC_SIZE, NDR_record, 8);
    memcpy(d + OOL_DESC_SIZE + 8, &n, 4);
    r->rights = calloc(n ? n : 1, sizeof *r->rights);
    for (uint32_t i = 0; i < n; i++) r->rights[r->nrights++] = (right){ t->threads[i], PORT_SEND };
    r->ool = calloc(1, sizeof *r->ool); r->oolsz = calloc(1, sizeof *r->oolsz);
    r->oolsz[0] = 4 * n; r->nool = 1;
    return r;
}

// thread_info: 0, or a Mach error
static int thread_measure(port *p, int flavor, int32_t *out, uint32_t *cnt) {
    if (flavor != 3 && flavor != 10) return KERN_INVALID_ARGUMENT;
    if (!p->tid || !p->ko_task || p->ko_task->dead) return KERN_TERMINATED;
    const wp_thread *w = wp_find_thread(wp_find(proc_picture(), p->ko_task->pid), p->tid);
    if (!w) return KERN_TERMINATED;    // it ended, or began since the picture
    if (flavor == 3) {                 // THREAD_BASIC_INFO: user, system time, cpu usage, policy, state, flags, suspends, sleep
        put_time(out, w->user); put_time(out + 2, w->kernel);
        // the usage (of 1000): over the thread's life, as Linux's ps has it (macOS: over its last seconds)
        out[4] = (int32_t)wp_share(w->user + w->kernel, w->created, 1000);
        out[5] = 1;                    // POLICY_TIMESHARE
        int waits = w->state == 5 || w->state == 6;
        out[6] = !waits ? 1 : w->reason == 5 || w->reason == 12 ? 2 : 3;   // running (or ready), stopped (Suspended), waiting
        out[8] = out[6] == 2;
        out[9] = out[6] == 3 ? (int32_t)wp_wait_seconds(w) : 0;
        *cnt = 10;
    } else {                           // THREAD_SCHED_TIMESHARE_INFO: max, base, current priority, depressed, its priority
        out[0] = 15; out[1] = w->base_prio; out[2] = w->prio; out[4] = -1;   // Windows's levels (8: normal)
        *cnt = 5;
    }
    return 0;
}
