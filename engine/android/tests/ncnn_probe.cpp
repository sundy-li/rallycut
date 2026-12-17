// Experimental test-only callback, not linked into the production AAR.
#include <chrono>
#include <condition_variable>
#include <cstdio>
#include <cstring>
#include <gpu.h>
#include <memory>
#include <mutex>
#include <net.h>
#include <string>
#include <thread>
#include <vector>

struct Probe {
  ncnn::Net net;
  int windows = 0;
  double seconds = 0;
  std::vector<float> input, heat;
  std::mutex mutex;
  std::condition_variable changed;
  enum State { idle, submitted, ready, stop } state = idle;
  int status = -1;
  std::thread worker;
  ~Probe() {
    if (!worker.joinable())
      return;
    {
      std::lock_guard lock(mutex);
      state = stop;
    }
    changed.notify_one();
    worker.join();
  }
};
struct Pair {
  std::unique_ptr<Probe> lanes[2];
  unsigned submitted = 0, collected = 0;
};
static Probe *open_lane(const char *, const char *path, uint32_t backend) {
  if (backend || ncnn::get_gpu_count() < 1)
    return nullptr;
  auto p = std::make_unique<Probe>();
  auto &opt = p->net.opt;
  opt.num_threads = 2;
  opt.use_vulkan_compute = true;
  opt.use_fp16_packed = opt.use_fp16_storage = opt.use_fp16_arithmetic = true;
  opt.use_cooperative_matrix = false;
  opt.use_winograd_convolution = opt.use_sgemm_convolution = false;
  opt.use_shader_local_memory = false;
  std::string base(path);
  if (p->net.load_param((base + ".param").c_str()) ||
      p->net.load_model((base + ".bin").c_str()))
    return nullptr;
  return p.release();
}
extern "C" void *probe_open(const char *lib, const char *path,
                            uint32_t backend) {
  try {
    auto pair = std::make_unique<Pair>();
    for (auto &lane : pair->lanes) {
      lane.reset(open_lane(lib, path, backend));
      if (!lane)
        return nullptr;
    }
    return pair.release();
  } catch (...) {
    return nullptr;
  }
}
extern "C" int32_t probe_predict(void *ptr, float *input, int32_t n,
                                 float *output) {
  using namespace std::chrono;
  if (!ptr || n != 1 || !input || !output)
    return -1;
  auto &p = *static_cast<Probe *>(ptr);
  auto start = steady_clock::now();
  auto ex = p.net.create_extractor();
  ncnn::Mat in(512, 288, 9, input), out;
  if (ex.input("in0", in) || ex.extract("out0", out) || out.w != 512 ||
      out.h != 288 || out.c != 3 || out.elemsize != 4 || out.elempack != 1)
    return -1;
  for (int i = 0; i < 3; i++)
    std::memcpy(output + i * 512 * 288, out.channel(i).data,
                512 * 288 * sizeof(float));
  p.seconds += duration<double>(steady_clock::now() - start).count();
  ++p.windows;
  return 0;
}
extern "C" int32_t probe_submit(void *ptr, float *input, int32_t n, float *) {
  auto &pair = *static_cast<Pair *>(ptr);
  auto &p = *pair.lanes[pair.submitted++ % 2];
  std::lock_guard lock(p.mutex);
  if (n != 1 || p.state != Probe::idle)
    return -1;
  try {
    p.input.assign(input, input + 9 * 512 * 288);
    p.heat.resize(3 * 512 * 288);
    if (!p.worker.joinable())
      p.worker = std::thread([&p] {
        std::unique_lock guard(p.mutex);
        for (;;) {
          p.changed.wait(guard, [&] {
            return p.state == Probe::submitted || p.state == Probe::stop;
          });
          if (p.state == Probe::stop)
            return;
          try {
            p.status = probe_predict(&p, p.input.data(), 1, p.heat.data());
          } catch (...) {
            p.status = -1;
          }
          p.state = Probe::ready;
          p.changed.notify_one();
        }
      });
  } catch (...) {
    return -1;
  }
  p.state = Probe::submitted;
  p.changed.notify_one();
  return 0;
}
extern "C" int32_t probe_collect(void *ptr, float *output) {
  auto &pair = *static_cast<Pair *>(ptr);
  auto &p = *pair.lanes[pair.collected++ % 2];
  std::unique_lock guard(p.mutex);
  p.changed.wait(guard, [&] { return p.state != Probe::submitted; });
  if (p.state != Probe::ready || p.status)
    return -1;
  p.state = Probe::idle;
  std::memcpy(output, p.heat.data(), p.heat.size() * sizeof(float));
  return 0;
}
extern "C" void probe_close(void *ptr) { delete static_cast<Pair *>(ptr); }
