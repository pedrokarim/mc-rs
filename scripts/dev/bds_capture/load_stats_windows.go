package main

import (
	"time"
	"unsafe"

	"golang.org/x/sys/windows"
)

// procStats lit le CPU et la mémoire d'un processus (API Win32 : GetProcessTimes, GetProcessMemoryInfo).
type procStats struct {
	handle         windows.Handle
	peakWorkingSet float64
}

// processMemoryCounters : PROCESS_MEMORY_COUNTERS_EX de psapi.h.
type processMemoryCounters struct {
	cb                         uint32
	pageFaultCount             uint32
	peakWorkingSetSize         uintptr
	workingSetSize             uintptr
	quotaPeakPagedPoolUsage    uintptr
	quotaPagedPoolUsage        uintptr
	quotaPeakNonPagedPoolUsage uintptr
	quotaNonPagedPoolUsage     uintptr
	pagefileUsage              uintptr
	peakPagefileUsage          uintptr
	privateUsage               uintptr
}

var procGetProcessMemoryInfo = windows.NewLazySystemDLL("psapi.dll").NewProc("GetProcessMemoryInfo")

func openProcStats(pid int) (*procStats, error) {
	h, err := windows.OpenProcess(windows.PROCESS_QUERY_LIMITED_INFORMATION|windows.PROCESS_VM_READ, false, uint32(pid))
	if err != nil {
		return nil, err
	}
	return &procStats{handle: h}, nil
}

// cpu : temps processeur consommé depuis le lancement (noyau et utilisateur).
func (p *procStats) cpu() (time.Duration, error) {
	var creation, exit, kernel, user windows.Filetime
	if err := windows.GetProcessTimes(p.handle, &creation, &exit, &kernel, &user); err != nil {
		return 0, err
	}
	ticks := func(f windows.Filetime) int64 { return int64(f.HighDateTime)<<32 | int64(f.LowDateTime) }
	return time.Duration((ticks(kernel) + ticks(user)) * 100), nil
}

// memory : ensemble de travail et mémoire privée, en Mio (0 si la lecture échoue).
func (p *procStats) memory() (working, private float64) {
	var c processMemoryCounters
	c.cb = uint32(unsafe.Sizeof(c))
	if r, _, _ := procGetProcessMemoryInfo.Call(uintptr(p.handle), uintptr(unsafe.Pointer(&c)), uintptr(c.cb)); r == 0 {
		return 0, 0
	}
	const mib = 1 << 20
	return float64(c.workingSetSize) / mib, float64(c.privateUsage) / mib
}

func (p *procStats) sampleMemory() {
	working, _ := p.memory()
	p.peakWorkingSet = max(p.peakWorkingSet, working)
}

func (p *procStats) close() {
	windows.CloseHandle(p.handle)
}
