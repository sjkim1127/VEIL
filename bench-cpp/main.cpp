// C++ comparison contestants for VEIL: simdjson (DOM) and yyjson.
//
// Reads the datasets dumped by `VEIL_DUMP_DATASETS=<dir> cargo bench --bench
// compare` (<dir>/index.txt lists dataset names, <dir>/<name>.json holds the
// JSON text) and prints throughput in the same format as benches/compare.rs so
// `cargo xtask` can merge the rows:
//
//   == <name> ...
//   simdjson dom   <MiB/s>
//   yyjson         <MiB/s>
//
// Both parsers validate the full input. simdjson's DOM parse builds its tape
// with a reused parser; yyjson builds an immutable DOM and frees it per
// iteration. Neither copies the input into a second buffer inside the timing
// (simdjson loads into a padded_string once, outside the timed region).
#include <algorithm>
#include <chrono>
#include <cstdio>
#include <cstdlib>
#include <fstream>
#include <iostream>
#include <sstream>
#include <string>
#include <vector>

#include "simdjson.h"
#include "yyjson.h"

static double mib(size_t bytes) { return bytes / (1024.0 * 1024.0); }

template <class F>
static double best_mib_per_s(size_t bytes, size_t iters, size_t runs, F f) {
  f();  // warm-up
  double best = 0;
  for (size_t r = 0; r < runs; r++) {
    auto start = std::chrono::steady_clock::now();
    for (size_t i = 0; i < iters; i++) f();
    std::chrono::duration<double> secs = std::chrono::steady_clock::now() - start;
    best = std::max(best, mib(bytes) * iters / secs.count());
  }
  return best;
}

int main(int argc, char** argv) {
  if (argc < 3) {
    std::fprintf(stderr, "usage: %s <datasets-dir> <runs>\n", argv[0]);
    return 2;
  }
  const std::string dir = argv[1];
  const size_t runs = std::strtoul(argv[2], nullptr, 10);

  std::ifstream index(dir + "/index.txt");
  std::string name;
  volatile size_t sink = 0;
  while (std::getline(index, name)) {
    if (name.empty()) continue;
    simdjson::padded_string text;
    if (simdjson::padded_string::load(dir + "/" + name + ".json").get(text)) {
      std::fprintf(stderr, "cannot read %s.json\n", name.c_str());
      return 1;
    }
    const size_t iters = std::clamp<size_t>(400ull * 1024 * 1024 / std::max<size_t>(text.size(), 1), 5, 200);
    std::printf("\n== %s (json %.2f MiB, %zu iterations x %zu runs) ==\n", name.c_str(),
                mib(text.size()), iters, runs);

    simdjson::dom::parser parser;
    {
      simdjson::dom::element root;
      if (parser.parse(text).get(root)) {
        std::fprintf(stderr, "simdjson rejected %s.json\n", name.c_str());
        return 1;
      }
    }
    double sj = best_mib_per_s(text.size(), iters, runs, [&] {
      simdjson::dom::element root;
      if (parser.parse(text).get(root)) std::abort();
      sink = sink + static_cast<size_t>(root.type());
    });

    double yy = best_mib_per_s(text.size(), iters, runs, [&] {
      yyjson_doc* doc = yyjson_read(text.data(), text.size(), 0);
      if (!doc) std::abort();
      sink = sink + yyjson_doc_get_val_count(doc);
      yyjson_doc_free(doc);
    });

    std::printf("%-30s%12.1f\n", "simdjson dom", sj);
    std::printf("%-30s%12.1f\n", "yyjson", yy);
  }
  return 0;
}
