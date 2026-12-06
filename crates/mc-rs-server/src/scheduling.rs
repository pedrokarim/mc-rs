//! Ordonnancement des threads du serveur par le système.
//!
//! Le serveur demande à Windows de ne pas le traiter comme une tâche de fond.
//! Lancé sans fenêtre au premier plan (service, script, console réduite ou cachée), un processus est classé
//! en tâche de fond : sur les processeurs hybrides (cœurs P et E, Intel depuis la 12e génération), Windows
//! place alors ses threads sur les cœurs E, et ignore ses demandes de résolution du minuteur. Mesuré le
//! 6 décembre 2026 sur un i7-13620H (6 cœurs P, 4 cœurs E), trente bots en vol (`bds-capture load`,
//! `vol-30`) : les quatorze workers de génération finissaient tous leurs chunks sur les quatre cœurs E, à
//! 11 % de calcul pour 89 % d'attente du processeur, et mc-rs livrait 1 660 chunks ; hors de ce régime, ils
//! se répartissent sur les seize processeurs et mc-rs en livre 15 046, plus que BDS dans la même mesure.
//!
//! `SetProcessInformation(ProcessPowerThrottling)`, avec les deux contrôles mis et l'état à zéro, sort le
//! processus de ce régime (documentation de `PROCESS_POWER_THROTTLING_STATE`). Sans effet hors de Windows.

/// Sort le processus du régime de tâche de fond de Windows (cœurs E, minuteur ignoré).
#[cfg(windows)]
pub fn opt_out_of_power_throttling() {
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcess, ProcessPowerThrottling, SetProcessInformation,
        PROCESS_POWER_THROTTLING_CURRENT_VERSION, PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
        PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION, PROCESS_POWER_THROTTLING_STATE,
    };
    let state = PROCESS_POWER_THROTTLING_STATE {
        Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED
            | PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION,
        StateMask: 0,
    };
    // SAFETY : `state` vit jusqu'au retour de l'appel et sa taille est celle passée ; le pseudo-handle de
    // `GetCurrentProcess` n'a pas à être fermé.
    let ok = unsafe {
        SetProcessInformation(
            GetCurrentProcess(),
            ProcessPowerThrottling,
            std::ptr::from_ref(&state).cast(),
            std::mem::size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
        )
    };
    if ok == 0 {
        tracing::warn!(
            "Windows refuse de sortir le serveur du régime de tâche de fond : {}",
            std::io::Error::last_os_error()
        );
    }
}

#[cfg(not(windows))]
pub fn opt_out_of_power_throttling() {}

/// Passe le thread appelant sous la priorité normale : les workers de génération occupent tous les cœurs quand
/// les joueurs explorent, la boucle principale et le réseau doivent passer avant eux.
#[cfg(windows)]
pub fn lower_current_thread_priority() {
    use windows_sys::Win32::System::Threading::{
        GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL,
    };
    // SAFETY : pseudo-handle du thread appelant, valide pendant l'appel.
    if unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) } == 0 {
        tracing::warn!(
            "Priorité du thread {:?} inchangée : {}",
            std::thread::current().name(),
            std::io::Error::last_os_error()
        );
    }
}

// shortcut: priorité des workers baissée sous Windows seulement (std n'a pas de priorité de thread), à faire
// avec `nice` ou `SCHED_IDLE` quand un serveur Linux montre la même concurrence.
#[cfg(not(windows))]
pub fn lower_current_thread_priority() {}
