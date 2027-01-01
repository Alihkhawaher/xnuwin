#pragma once
#include <stdint.h>
#include <windows.h>
#include <stddef.h>

enum { MR_ANON = 1, MR_STACK, MR_CODE, MR_STACKFILE, MR_HEAPFILE };
typedef struct { uint64_t addr, size; int kind; uint32_t lazy; } mregion;   // lazy: committed on first touch, with this protection
#define MEM_MAX_REGIONS 8192

void mem_track(uint64_t addr, uint64_t size, int kind);
void mem_track_lazy(uint64_t addr, uint64_t size, uint32_t winprot);   // reserved only: mem_fault commits it as it is touched
int mem_fault(uint64_t addr);          // the exception handler: a touch of a lazy region's uncommitted page (1: committed)
void mem_prepare(uint64_t addr, uint64_t len, int write);   // Windows itself is about to read (or write) [addr, addr+len)
void mem_commit_range(uint64_t addr, uint64_t len);        // mprotect: commit a lazy region's pages there first
int mem_protect_none(uint64_t addr, uint64_t len);   // to no access: committed pages only, reserved ones stay so
void mem_untrack(uint64_t addr);
void mem_stack_gone(uint64_t base);                  // a part of it was freed: if that was the last one, all of it goes
void vm_late_wait(uint64_t addr, uint64_t size);     // kern.c: before something new is put at a fixed address
void mem_release_all(void);            // execve: free the old image's memory (other threads stopped)
int mem_snapshot(mregion *out, int max);
// Memory that is freed to be mapped again in its place (kern.c, private memory becoming shared) holds place_lk; every
// allocation of xnuwin's that takes any free address waits for it, so none lands in the hole.
extern SRWLOCK place_lk;
void *place_alloc(void *want, SIZE_T size, DWORD type, DWORD prot);
void *place_alloc_aligned(void *want, SIZE_T size, DWORD type, DWORD prot, uint64_t align);
int place_swap(uint64_t base, uint64_t size, HANDLE sec, uint64_t off, DWORD prot);
void *place_map(HANDLE sec, DWORD access, uint64_t off, SIZE_T size, void *want);
uint64_t place_split_aligned(uint64_t size, uint64_t low, uint64_t align);   // free addresses, held, as two parts: [0, low) and the rest
int place_hold(uint64_t at, uint64_t size);                // hold these addresses
int place_view(uint64_t at, uint64_t size, HANDLE sec, uint64_t off);   // a part that is held becomes a view (1: done)
int place_unview(uint64_t at);                             // a view goes, its addresses stay held
int place_fill(uint64_t at, uint64_t size);                // or private memory
void *stack_alloc(uint64_t size, uint64_t own);            // filemem.c: memory not charged to the commit limit
void *filemem_alloc(uint64_t size, uint64_t align);
uint64_t filemem_free(uint64_t addr, uint64_t size);
int filemem_hold(uint64_t addr, uint64_t size);
int filemem_has(uint64_t addr);
int filemem_used(uint64_t addr, uint64_t size, uint8_t *used);
int filemem_fork(uint64_t addr, uint64_t size);
int place_begin(uint64_t base, uint64_t size);            // that memory is about to be swapped (place_lk held): its slot
void place_end(int slot);
int place_fault(uint64_t addr, int write);                // the exception handler: a touch of memory being swapped (1: it is back)
HANDLE place_thread(LPTHREAD_START_ROUTINE f, void *arg);   // a thread for macOS code (Windows places its stack)
