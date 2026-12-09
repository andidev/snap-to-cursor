// Lists every process macOS holds responsible to a given app (the app itself and its WebKit
// helpers), with its memory footprint (what Activity Monitor calls Memory) and CPU time so far.
//
//   cc -O2 -o mac-procs scripts/perf/mac-procs.c && ./mac-procs <app pid>
//
// Output, one line per process: pid<TAB>footprint_bytes<TAB>cpu_ns<TAB>name
#include <libproc.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/resource.h>

// Private but stable since macOS 10.14; Activity Monitor groups WebKit helpers the same way.
extern int responsibility_get_pid_responsible_for_pid(pid_t);

int main(int argc, char **argv) {
  if (argc != 2) { fprintf(stderr, "usage: %s <app pid>\n", argv[0]); return 2; }
  pid_t app = (pid_t)atoi(argv[1]);
  int n = proc_listallpids(NULL, 0);
  pid_t *pids = calloc((size_t)n + 64, sizeof(pid_t));
  n = proc_listallpids(pids, (int)((n + 64) * sizeof(pid_t)));
  for (int i = 0; i < n; i++) {
    pid_t p = pids[i];
    if (p != app && responsibility_get_pid_responsible_for_pid(p) != app) continue;
    struct rusage_info_v4 ri;
    if (proc_pid_rusage(p, RUSAGE_INFO_V4, (rusage_info_t *)&ri) != 0) continue;
    char name[2 * MAXCOMLEN + 1] = "";
    proc_name(p, name, sizeof name);
    printf("%d\t%llu\t%llu\t%s\n", p, ri.ri_phys_footprint, ri.ri_user_time + ri.ri_system_time, name);
  }
  return 0;
}
