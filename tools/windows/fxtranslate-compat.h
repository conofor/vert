// For the translation engine on Windows. Forced into fxtranslate's one C++
// file with -include (see env.sh next to this file).
//
// The file allocates its aligned buffers with std::aligned_alloc and releases
// them with std::free, as on Linux. The C run time of Windows has neither
// pair: no aligned_alloc at all, and _aligned_malloc, which has to be paired
// with _aligned_free. Without this file the build script of the engine gives
// up on its SIMD kernel (it only prints a warning), and translation runs on
// the scalar kernel, several times slower.
//
// Here std::aligned_alloc is _aligned_malloc, and std::free becomes
// fxt_compat::free: it frees with _aligned_free what came from
// fxt_compat::aligned_alloc and with ::free everything else, so that a
// `free(` in a header included afterwards keeps its meaning.

#pragma once

#include <cstddef>
#include <cstdlib>
#include <malloc.h>
#include <mutex>
#include <unordered_set>

#if defined(_WIN32)

namespace fxt_compat {

inline std::mutex mutex;
inline std::unordered_set<void *> blocks;

inline void *aligned_alloc(std::size_t alignment, std::size_t size) {
  void *block = _aligned_malloc(size, alignment);
  if (block != nullptr) {
    std::lock_guard<std::mutex> lock(mutex);
    blocks.insert(block);
  }
  return block;
}

inline void free(void *block) {
  bool ours = false;
  {
    std::lock_guard<std::mutex> lock(mutex);
    ours = blocks.erase(block) != 0;
  }
  if (ours) {
    _aligned_free(block);
  } else {
    ::free(block);
  }
}

}  // namespace fxt_compat

namespace std {

inline void *fxt_aligned_alloc(std::size_t alignment, std::size_t size) {
  return ::fxt_compat::aligned_alloc(alignment, size);
}

inline void fxt_free(void *block) { ::fxt_compat::free(block); }

}  // namespace std

#define aligned_alloc(alignment, size) fxt_aligned_alloc((alignment), (size))
#define free(block) fxt_free((block))

#endif  // _WIN32
