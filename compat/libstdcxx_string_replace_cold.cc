// glibc >= 2.38 headers redirect strtol/strtoul/... to __isoc23_* when the
// GNU/C23 feature macros are active.  This file implements those __isoc23_*
// compatibility symbols for older runtimes, so the calls below must resolve to
// the traditional libc entry points instead of recursively calling themselves.
// Keep this undef before any system header is included (g++ predefines
// _GNU_SOURCE on glibc Linux).
#ifdef _GNU_SOURCE
#undef _GNU_SOURCE
#endif

#include <cstddef>
#include <cstdlib>
#include <cstring>

extern "C" void aerie_replace_cold_char(void *, char *p, std::size_t len1, const char *s,
                                        std::size_t len2, std::size_t how_much)
    asm("_ZNSt7__cxx1112basic_stringIcSt11char_traitsIcESaIcEE15_M_replace_coldEPcmPKcmm");

extern "C" void aerie_replace_cold_char(void *, char *p, std::size_t len1, const char *s,
                                        std::size_t len2, std::size_t how_much) {
    void *copy = nullptr;
    if (len2 != 0) {
        copy = std::malloc(len2);
        if (copy == nullptr) {
            std::abort();
        }
        std::memcpy(copy, s, len2);
    }
    if (how_much != 0 && len1 != len2) {
        std::memmove(p + len2, p + len1, how_much);
    }
    if (len2 != 0) {
        std::memcpy(p, copy, len2);
        std::free(copy);
    }
}

extern "C" void aerie_replace_cold_wchar(void *, wchar_t *p, std::size_t len1, const wchar_t *s,
                                         std::size_t len2, std::size_t how_much)
    asm("_ZNSt7__cxx1112basic_stringIwSt11char_traitsIwESaIwEE15_M_replace_coldEPwmPKwmm");

extern "C" void aerie_replace_cold_wchar(void *, wchar_t *p, std::size_t len1, const wchar_t *s,
                                         std::size_t len2, std::size_t how_much) {
    wchar_t *copy = nullptr;
    if (len2 != 0) {
        copy = static_cast<wchar_t *>(std::malloc(len2 * sizeof(wchar_t)));
        if (copy == nullptr) {
            std::abort();
        }
        std::memcpy(copy, s, len2 * sizeof(wchar_t));
    }
    if (how_much != 0 && len1 != len2) {
        std::memmove(p + len2, p + len1, how_much * sizeof(wchar_t));
    }
    if (len2 != 0) {
        std::memcpy(p, copy, len2 * sizeof(wchar_t));
        std::free(copy);
    }
}

extern "C" long __isoc23_strtol(const char *nptr, char **endptr, int base) {
    return std::strtol(nptr, endptr, base);
}

extern "C" unsigned long __isoc23_strtoul(const char *nptr, char **endptr, int base) {
    return std::strtoul(nptr, endptr, base);
}

extern "C" long long __isoc23_strtoll(const char *nptr, char **endptr, int base) {
    return std::strtoll(nptr, endptr, base);
}

extern "C" unsigned long long __isoc23_strtoull(const char *nptr, char **endptr, int base) {
    return std::strtoull(nptr, endptr, base);
}

extern "C" long long __isoc23_strtoll_l(const char *nptr, char **endptr, int base, void *) {
    return std::strtoll(nptr, endptr, base);
}

extern "C" unsigned long long __isoc23_strtoull_l(const char *nptr, char **endptr, int base, void *) {
    return std::strtoull(nptr, endptr, base);
}
