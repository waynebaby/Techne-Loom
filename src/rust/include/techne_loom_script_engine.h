#ifndef TECHNE_LOOM_SCRIPT_ENGINE_H
#define TECHNE_LOOM_SCRIPT_ENGINE_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#define LOOM_LUA_STATUS_OK 0
#define LOOM_LUA_STATUS_INVALID_ARGUMENT 1
#define LOOM_LUA_STATUS_SCRIPT_ERROR 2
#define LOOM_LUA_STATUS_PANIC 3
#define LOOM_LUA_STATUS_OUTPUT_BUFFER_TOO_SMALL 4

uint32_t loom_lua_abi_version(void);

/* Immutable UTF-8 workflow projections, without a trailing NUL.
 * A short buffer receives no bytes. output_len receives the required size. */
int32_t loom_workflow_output_catalog_v1(uint8_t *output, size_t output_capacity,
                                        size_t *output_len);
int32_t loom_workflow_policy_catalog_v1(uint8_t *output, size_t output_capacity,
                                        size_t *output_len);

int32_t loom_lua_cancel_flag_init_v1(uint8_t *flag);
int32_t loom_lua_cancel_flag_request_v1(uint8_t *flag);

int32_t loom_lua_compile_v1(const uint8_t *source, size_t source_len,
                            uint8_t *error, size_t error_capacity,
                            size_t *error_len);

int32_t loom_lua_eval_bool_v1(const uint8_t *source, size_t source_len,
                              uint8_t *result, uint8_t *error,
                              size_t error_capacity, size_t *error_len);

int32_t loom_lua_eval_context_v1(
    const uint8_t *source, size_t source_len,
    const uint8_t *catalog_json, size_t catalog_len,
    const uint8_t *context_json, size_t context_len,
    uint8_t *result, uint8_t *error, size_t error_capacity,
    size_t *error_len);

int32_t loom_lua_eval_context_cancellable_v1(
    const uint8_t *source, size_t source_len,
    const uint8_t *catalog_json, size_t catalog_len,
    const uint8_t *context_json, size_t context_len,
    const uint8_t *cancel_flag,
    uint8_t *result, uint8_t *error, size_t error_capacity,
    size_t *error_len);

int32_t loom_lua_eval_context_json_v1(
    const uint8_t *source, size_t source_len,
    const uint8_t *catalog_json, size_t catalog_len,
    const uint8_t *context_json, size_t context_len,
    uint8_t *output, size_t output_capacity, size_t *output_len,
    uint8_t *error, size_t error_capacity, size_t *error_len);

int32_t loom_lua_eval_context_json_cancellable_v1(
    const uint8_t *source, size_t source_len,
    const uint8_t *catalog_json, size_t catalog_len,
    const uint8_t *context_json, size_t context_len,
    const uint8_t *cancel_flag,
    uint8_t *output, size_t output_capacity, size_t *output_len,
    uint8_t *error, size_t error_capacity, size_t *error_len);

int32_t loom_lua_eval_authoring_json_cancellable_v1(
    const uint8_t *source, size_t source_len,
    const uint8_t *inputs_json, size_t inputs_len,
    const uint8_t *cancel_flag,
    uint8_t *output, size_t output_capacity, size_t *output_len,
    uint8_t *error, size_t error_capacity, size_t *error_len);

#ifdef __cplusplus
}
#endif

#endif
