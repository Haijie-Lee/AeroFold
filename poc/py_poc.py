import sys, time, blake3, psutil, os
path = sys.argv[1]
h = blake3.blake3()
t0 = time.perf_counter()
total = 0
proc = psutil.Process(os.getpid())
peak = 0
with open(path, 'rb') as f:
    while True:
        chunk = f.read(8 * 1024 * 1024)
        if not chunk:
            break
        h.update(chunk)
        total += len(chunk)
        m = proc.memory_info().rss
        if m > peak:
            peak = m
el = time.perf_counter() - t0
print("bytes=%d elapsed_s=%.3f throughput_MBps=%.1f peak_mem_MB=%.1f hash=%s"
      % (total, el, total / el / 1e6, peak / 1e6, h.hexdigest()[:16]))
