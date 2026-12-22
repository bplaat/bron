#include <algorithm>
#include <cctype>
#include <string>

// A function for languages that can only call C
extern "C" int count_letters(const char* text) {
    std::string letters(text);
    return static_cast<int>(
        std::count_if(letters.begin(), letters.end(), [](unsigned char c) { return std::isalpha(c); }));
}
