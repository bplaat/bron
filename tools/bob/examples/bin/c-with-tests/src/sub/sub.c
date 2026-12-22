#include "sub.h"

int sub(int a, int b) {
    return a - b;
}

// MARK: Tests
#ifdef TEST

#include <CUnit/Basic.h>
#include <mul/mul.h>

#include "../add.h"

void test_sub(void) {
    CU_ASSERT_EQUAL(sub(3, 4), -1);
    CU_ASSERT_EQUAL(sub(-1, 1), -2);
    CU_ASSERT_EQUAL(sub(0, 0), 0);
    CU_ASSERT_EQUAL(sub(-3, -4), 1);
}

void test_sub_invalid(void) {
    CU_ASSERT_NOT_EQUAL(sub(3, 4), 0);
    CU_ASSERT_NOT_EQUAL(sub(-1, 1), 0);
    CU_ASSERT_NOT_EQUAL(sub(0, 0), 1);
    CU_ASSERT_NOT_EQUAL(sub(-3, -4), -2);
}

// Tests can use other files and dependencies
void test_sub_add_mul(void) {
    CU_ASSERT_EQUAL(sub(add(3, 4), mul(2, 3)), 1);
}

#endif
