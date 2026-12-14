cmake_minimum_required(VERSION 3.20)
project(plugin_ipc LANGUAGES C)

# Default to RelWithDebInfo for single-config generators
if(NOT CMAKE_CONFIGURATION_TYPES AND NOT CMAKE_BUILD_TYPE)
    set(CMAKE_BUILD_TYPE RelWithDebInfo CACHE STRING "Build type" FORCE)
    set_property(CACHE CMAKE_BUILD_TYPE PROPERTY STRINGS Debug Release RelWithDebInfo MinSizeRel)
endif()

include(CTest)

set(CMAKE_C_STANDARD 11)
set(CMAKE_C_STANDARD_REQUIRED ON)
set(CMAKE_C_EXTENSIONS ON)

set(CMAKE_ARCHIVE_OUTPUT_DIRECTORY "${CMAKE_BINARY_DIR}/lib")
set(CMAKE_LIBRARY_OUTPUT_DIRECTORY "${CMAKE_BINARY_DIR}/lib")
set(CMAKE_RUNTIME_OUTPUT_DIRECTORY "${CMAKE_BINARY_DIR}/bin")

find_package(Threads REQUIRED)

# Coverage build option: adds -fprofile-arcs -ftest-coverage to all C targets
option(NETIPC_COVERAGE "Enable code coverage instrumentation (gcov)" OFF)
if(NETIPC_COVERAGE)
    add_compile_options(-fprofile-arcs -ftest-coverage -O0 -g)
    add_link_options(-fprofile-arcs -ftest-coverage)
endif()

# Fuzz, stress, chaos, scale and benchmark-policy suites are not correctness
# tests: they run only from tests/run-extended-*.sh, before Netdata vendoring.
option(NETIPC_EXTENDED_TESTS "Register fuzz, stress, scale and benchmark-policy tests" OFF)

# Detect Windows runtime (native or MSYS/Cygwin)
set(NETIPC_WINDOWS_RUNTIME OFF)
if(WIN32 OR CYGWIN OR CMAKE_SYSTEM_NAME STREQUAL "MSYS")
    set(NETIPC_WINDOWS_RUNTIME ON)
endif()

# POSIX service stack: every non-Windows system.
set(NETIPC_POSIX_RUNTIME OFF)
if(NOT NETIPC_WINDOWS_RUNTIME)
    set(NETIPC_POSIX_RUNTIME ON)
endif()

# POSIX SHM data plane: Linux and FreeBSD, it needs a futex-style wait (Linux
# futex, FreeBSD _umtx_op). Other POSIX systems build the SHM API as stubs and
# negotiate the baseline profile.
set(NETIPC_POSIX_SHM OFF)
if(NETIPC_POSIX_RUNTIME AND CMAKE_SYSTEM_NAME MATCHES "^(Linux|FreeBSD)$")
    set(NETIPC_POSIX_SHM ON)
endif()
# Go builds its SHM data plane on Linux and on FreeBSD amd64 and 386 only,
# where its raw syscall layouts are tested.
set(NETIPC_GO_POSIX_SHM OFF)
if(NETIPC_POSIX_SHM AND (CMAKE_SYSTEM_NAME STREQUAL "Linux" OR
        CMAKE_SYSTEM_PROCESSOR MATCHES "^(amd64|AMD64|x86_64|i386|i686)$"))
    set(NETIPC_GO_POSIX_SHM ON)
endif()
# Test-only linker wrap of the SHM allocation call, for injected failures.
if(CMAKE_SYSTEM_NAME STREQUAL "FreeBSD")
    set(NETIPC_SHM_ALLOCATE_WRAP "LINKER:--wrap=posix_fallocate")
else()
    set(NETIPC_SHM_ALLOCATE_WRAP "LINKER:--wrap=fallocate" "LINKER:--wrap=fallocate64")
endif()


# --- C library: protocol (Codec + L1 wire envelope) ----------------------

add_library(netipc_protocol STATIC
    src/libnetdata/netipc/src/protocol/netipc_protocol.c
    src/libnetdata/netipc/src/protocol/netipc_protocol_increment.c
    src/libnetdata/netipc/src/protocol/netipc_protocol_string_reverse.c
    src/libnetdata/netipc/src/protocol/netipc_protocol_cgroups_snapshot.c
    src/libnetdata/netipc/src/protocol/netipc_protocol_lookup_common.c
    src/libnetdata/netipc/src/protocol/netipc_protocol_cgroups_lookup.c
    src/libnetdata/netipc/src/protocol/netipc_protocol_apps_lookup.c
    src/libnetdata/netipc/src/protocol/netipc_protocol_collection_ownership.c
)
target_include_directories(netipc_protocol PUBLIC
    src/libnetdata/netipc/include
)

# --- C library: L1 POSIX UDS transport ------------------------------------

if(NOT NETIPC_WINDOWS_RUNTIME)
    add_library(netipc_uds STATIC
        src/libnetdata/netipc/src/transport/posix/netipc_uds.c
        src/libnetdata/netipc/src/transport/posix/netipc_uds_handshake.c
        src/libnetdata/netipc/src/transport/posix/netipc_uds_inflight.c
        src/libnetdata/netipc/src/transport/posix/netipc_uds_lifecycle.c
        src/libnetdata/netipc/src/transport/posix/netipc_uds_receive.c
        src/libnetdata/netipc/src/transport/posix/netipc_uds_send.c
    )
    target_include_directories(netipc_uds PUBLIC
        src/libnetdata/netipc/include
    )
    target_link_libraries(netipc_uds PUBLIC netipc_protocol Threads::Threads)

    # --- C library: L1 POSIX SHM transport (stubs off Linux) ----------------

    if(NETIPC_POSIX_RUNTIME)
        add_library(netipc_shm STATIC
            src/libnetdata/netipc/src/transport/posix/netipc_shm.c
        )
        target_include_directories(netipc_shm PUBLIC
            src/libnetdata/netipc/include
        )
        target_link_libraries(netipc_shm PUBLIC netipc_protocol)

        # --- C library: L2 service orchestration --------------------------------

        add_library(netipc_service STATIC
            src/libnetdata/netipc/src/service/netipc_service_common.c
            src/libnetdata/netipc/src/service/netipc_service_cgroups_cache_common.c
            src/libnetdata/netipc/src/service/netipc_service_cgroups_cache.c
            src/libnetdata/netipc/src/service/netipc_service_cgroups_snapshot.c
            src/libnetdata/netipc/src/service/netipc_service_cgroups_lookup.c
            src/libnetdata/netipc/src/service/netipc_service_apps_lookup.c
            src/libnetdata/netipc/src/service/netipc_service_collection_ownership.c
            src/libnetdata/netipc/src/service/netipc_service.c
            src/libnetdata/netipc/src/service/netipc_service_posix_client.c
            src/libnetdata/netipc/src/service/netipc_service_posix_client_connect.c
            src/libnetdata/netipc/src/service/netipc_service_posix_client_call.c
            src/libnetdata/netipc/src/service/netipc_service_posix_server.c
            src/libnetdata/netipc/src/service/netipc_service_posix_server_session.c
        )
        target_include_directories(netipc_service PUBLIC
            src/libnetdata/netipc/include
        )
        target_link_libraries(netipc_service PUBLIC
            netipc_protocol netipc_uds netipc_shm Threads::Threads
        )
    endif()
endif()

# --- C library: L1 Windows Named Pipe transport ----------------------------

if(NETIPC_WINDOWS_RUNTIME)
    add_library(netipc_named_pipe STATIC
        src/libnetdata/netipc/src/transport/windows/netipc_named_pipe.c
        src/libnetdata/netipc/src/transport/windows/netipc_win_security.c
    )
    target_include_directories(netipc_named_pipe PUBLIC
        src/libnetdata/netipc/include
    )
    target_link_libraries(netipc_named_pipe PUBLIC netipc_protocol advapi32)

    # --- C library: L1 Windows SHM transport --------------------------------

    add_library(netipc_win_shm STATIC
        src/libnetdata/netipc/src/transport/windows/netipc_win_shm.c
    )
    target_include_directories(netipc_win_shm PUBLIC
        src/libnetdata/netipc/include
    )
    target_link_libraries(netipc_win_shm PUBLIC netipc_protocol netipc_named_pipe)

    # --- C library: L2/L3 Windows service orchestration ----------------------

    add_library(netipc_service_win STATIC
        src/libnetdata/netipc/src/service/netipc_service_common.c
        src/libnetdata/netipc/src/service/netipc_service_cgroups_cache_common.c
        src/libnetdata/netipc/src/service/netipc_service_cgroups_cache.c
        src/libnetdata/netipc/src/service/netipc_service_cgroups_snapshot.c
        src/libnetdata/netipc/src/service/netipc_service_cgroups_lookup.c
        src/libnetdata/netipc/src/service/netipc_service_apps_lookup.c
        src/libnetdata/netipc/src/service/netipc_service_collection_ownership.c
        src/libnetdata/netipc/src/service/netipc_service_win.c
        src/libnetdata/netipc/src/service/netipc_service_win_client.c
        src/libnetdata/netipc/src/service/netipc_service_win_client_connect.c
        src/libnetdata/netipc/src/service/netipc_service_win_client_call.c
        src/libnetdata/netipc/src/service/netipc_service_win_server.c
        src/libnetdata/netipc/src/service/netipc_service_win_server_session.c
    )
    target_include_directories(netipc_service_win PUBLIC
        src/libnetdata/netipc/include
    )
    target_link_libraries(netipc_service_win PUBLIC
        netipc_protocol netipc_named_pipe netipc_win_shm
    )
endif()

# --- Rust crate -----------------------------------------------------------
find_program(CARGO_EXECUTABLE cargo)

if(CARGO_EXECUTABLE)
    set(NETIPC_RUST_CRATE_DIR "${CMAKE_SOURCE_DIR}/src/crates/netipc")

    add_custom_target(netipc_rust ALL
        COMMAND ${CARGO_EXECUTABLE} build
        WORKING_DIRECTORY "${NETIPC_RUST_CRATE_DIR}"
        COMMENT "Building Rust netipc crate"
    )
endif()

# --- Go package -----------------------------------------------------------
find_program(GO_EXECUTABLE go)

if(GO_EXECUTABLE)
    set(NETIPC_GO_PKG_DIR "${CMAKE_SOURCE_DIR}/src/go")
    set(NETIPC_GO_FIXTURE_DIR "${CMAKE_SOURCE_DIR}/tests/fixtures/go")

    add_custom_target(netipc_go_test
        COMMAND ${CMAKE_COMMAND} -E env CGO_ENABLED=0
            ${GO_EXECUTABLE} test ./pkg/netipc/protocol/
        WORKING_DIRECTORY "${NETIPC_GO_PKG_DIR}"
        COMMENT "Running Go netipc protocol tests"
    )

    add_custom_target(interop_codec_go ALL
        COMMAND ${CMAKE_COMMAND} -E env CGO_ENABLED=0
            ${GO_EXECUTABLE} build -o "${CMAKE_BINARY_DIR}/bin/interop_codec_go" ./cmd/interop_codec
        WORKING_DIRECTORY "${CMAKE_SOURCE_DIR}/tests/fixtures/go"
        COMMENT "Building Go interop codec binary"
    )
endif()

# --- Tests ----------------------------------------------------------------
enable_testing()

add_executable(test_protocol tests/test_protocol.c)
target_link_libraries(test_protocol PRIVATE netipc_protocol)
add_test(NAME test_protocol COMMAND test_protocol)

if(NETIPC_EXTENDED_TESTS)
    add_test(NAME test_windows_bench_stability_policy
        COMMAND bash "${CMAKE_SOURCE_DIR}/tests/test_windows_bench_stability_policy.sh"
        WORKING_DIRECTORY "${CMAKE_SOURCE_DIR}"
    )
endif()

add_executable(interop_codec_c tests/fixtures/c/interop_codec.c)
target_link_libraries(interop_codec_c PRIVATE netipc_protocol)

if(CARGO_EXECUTABLE)
    add_test(NAME test_protocol_rust
        COMMAND ${CARGO_EXECUTABLE} test protocol::
        WORKING_DIRECTORY "${NETIPC_RUST_CRATE_DIR}"
    )
    set_tests_properties(test_protocol_rust PROPERTIES
        TIMEOUT 60
        RESOURCE_LOCK rust_protocol_tests
    )
endif()

if(GO_EXECUTABLE)
    add_test(NAME test_protocol_go
        COMMAND ${CMAKE_COMMAND} -E env CGO_ENABLED=0
            ${GO_EXECUTABLE} test ./pkg/netipc/protocol/
        WORKING_DIRECTORY "${NETIPC_GO_PKG_DIR}"
    )
endif()

if(CARGO_EXECUTABLE AND GO_EXECUTABLE)
    add_test(NAME interop_codec
        COMMAND ${CMAKE_COMMAND} -E env
            "NIPC_INTEROP_CODEC_BUILD_DIR=${CMAKE_BINARY_DIR}"
            bash "${CMAKE_SOURCE_DIR}/tests/interop_codec.sh"
        WORKING_DIRECTORY "${CMAKE_SOURCE_DIR}"
    )
elseif(CARGO_EXECUTABLE)
    add_test(NAME interop_codec
        COMMAND ${CMAKE_COMMAND} -E env
            "NIPC_INTEROP_CODEC_BUILD_DIR=${CMAKE_BINARY_DIR}"
            bash "${CMAKE_SOURCE_DIR}/tests/interop_codec.sh"
        WORKING_DIRECTORY "${CMAKE_SOURCE_DIR}"
    )
endif()

# --- Fuzz harness (standalone mode for CI) --------------------------------

add_executable(fuzz_protocol tests/fuzz_protocol.c)
target_compile_definitions(fuzz_protocol PRIVATE FUZZ_STANDALONE)
target_link_libraries(fuzz_protocol PRIVATE netipc_protocol)

# CTest fuzz targets: short 30-second runs with random input via /dev/urandom.
# Each test generates random data and feeds it to the standalone harness.
if(NETIPC_EXTENDED_TESTS)
add_test(NAME fuzz_protocol_30s
    COMMAND bash -c "head -c 65536 /dev/urandom | $<TARGET_FILE:fuzz_protocol>"
)
set_tests_properties(fuzz_protocol_30s PROPERTIES TIMEOUT 60)
endif()

if(GO_EXECUTABLE AND NETIPC_EXTENDED_TESTS)
    # Go fuzz targets: short runs with timeout headroom. The extended fuzz
    # script owns longer fuzz coverage; CTest should fail only on real crashes.
    foreach(FUZZ_TARGET
        FuzzDecodeHeader
        FuzzDecodeChunkHeader
        FuzzDecodeHello
        FuzzDecodeHelloAck
        FuzzDecodeCgroupsRequest
        FuzzDecodeCgroupsResponse
        FuzzDecodeCgroupsLookupRequest
        FuzzDecodeCgroupsLookupResponse
        FuzzDecodeAppsLookupRequest
        FuzzDecodeAppsLookupResponse
        FuzzDecodeOwnershipRequest
        FuzzDecodeOwnershipResponse
        FuzzBatchDirDecode
        FuzzBatchItemGet
    )
        add_test(NAME go_${FUZZ_TARGET}
            COMMAND ${CMAKE_COMMAND} -E env CGO_ENABLED=0
                ${GO_EXECUTABLE} test -tags netipc_extended -fuzz=^${FUZZ_TARGET}$ -fuzztime=20s
                ./pkg/netipc/protocol/
            WORKING_DIRECTORY "${NETIPC_GO_PKG_DIR}"
        )
        set_tests_properties(go_${FUZZ_TARGET} PROPERTIES
            TIMEOUT 120
            RESOURCE_LOCK go_fuzz_tests
            RUN_SERIAL TRUE
        )
    endforeach()
endif()

# --- L1 UDS transport tests -----------------------------------------------

if(NOT NETIPC_WINDOWS_RUNTIME)
    add_executable(test_uds tests/fixtures/c/test_uds.c)
    target_link_libraries(test_uds PRIVATE netipc_uds netipc_protocol Threads::Threads)
    target_compile_definitions(test_uds PRIVATE NIPC_INTERNAL_TESTING=1)
    # The stream packet helpers are internal to the transport.
    target_include_directories(test_uds PRIVATE
        src/libnetdata/netipc/src/transport/posix)
    if(NOT APPLE)
        # Deterministic EINTR injection; ld64 has no --wrap.
        target_sources(test_uds PRIVATE tests/fixtures/c/uds_eintr_wrap.c)
        target_compile_definitions(test_uds PRIVATE NIPC_TEST_EINTR_WRAP=1)
        target_link_options(test_uds PRIVATE
            "LINKER:--wrap=send" "LINKER:--wrap=sendmsg" "LINKER:--wrap=__sendmsg64"
            "LINKER:--wrap=recv" "LINKER:--wrap=bind" "LINKER:--wrap=accept4")
    endif()
    add_test(NAME test_uds COMMAND test_uds)
    set_tests_properties(test_uds PROPERTIES TIMEOUT 30)

    # C interop binary for cross-language UDS tests
    add_executable(interop_uds_c tests/fixtures/c/interop_uds.c)
    target_link_libraries(interop_uds_c PRIVATE netipc_uds netipc_protocol)
endif()

# --- L1 SHM transport tests (Linux and FreeBSD) ----------------------------

if(NETIPC_POSIX_SHM)
    add_library(netipc_shm_fallocate_test_wrap OBJECT
        tests/fixtures/c/shm_fallocate_wrap.c
    )
    target_compile_definitions(netipc_shm_fallocate_test_wrap PRIVATE
        NIPC_INTERNAL_TESTING=1
    )
    target_include_directories(netipc_shm_fallocate_test_wrap PRIVATE
        src/libnetdata/netipc/include
    )

    add_executable(test_shm tests/fixtures/c/test_shm.c)
    target_sources(test_shm PRIVATE
        $<TARGET_OBJECTS:netipc_shm_fallocate_test_wrap>
    )
    target_compile_definitions(test_shm PRIVATE NIPC_INTERNAL_TESTING=1)
    target_link_options(test_shm PRIVATE ${NETIPC_SHM_ALLOCATE_WRAP})
    target_link_libraries(test_shm PRIVATE netipc_shm netipc_uds netipc_protocol Threads::Threads)
    add_test(NAME test_shm COMMAND test_shm)
    set_tests_properties(test_shm PROPERTIES TIMEOUT 30)

    add_executable(test_shm_timeout tests/fixtures/c/test_shm_timeout.c)
    target_link_libraries(test_shm_timeout PRIVATE netipc_shm)
    add_test(NAME test_shm_timeout COMMAND test_shm_timeout)
    set_tests_properties(test_shm_timeout PROPERTIES TIMEOUT 25)

    # C SHM interop binary
    add_executable(interop_shm_c tests/fixtures/c/interop_shm.c)
    target_link_libraries(interop_shm_c PRIVATE netipc_shm netipc_protocol)
endif()

# --- L2 service orchestration tests ----------------------------------------

if(NETIPC_POSIX_RUNTIME)
    add_executable(test_service tests/fixtures/c/test_service.c)
    target_link_libraries(test_service PRIVATE
        netipc_service netipc_shm netipc_uds netipc_protocol Threads::Threads
    )
    target_compile_definitions(test_service PRIVATE NIPC_INTERNAL_TESTING=1)
    if(NETIPC_POSIX_SHM)
        target_sources(test_service PRIVATE
            $<TARGET_OBJECTS:netipc_shm_fallocate_test_wrap>
        )
        target_link_options(test_service PRIVATE ${NETIPC_SHM_ALLOCATE_WRAP})
    endif()
    add_test(NAME test_service COMMAND test_service)
    set_tests_properties(test_service PROPERTIES TIMEOUT 60)

    add_executable(test_service_extra tests/fixtures/c/test_service_extra.c)
    target_link_libraries(test_service_extra PRIVATE
        netipc_service netipc_shm netipc_uds netipc_protocol Threads::Threads
    )
    target_include_directories(test_service_extra PRIVATE
        src/libnetdata/netipc/src/service
    )
    target_compile_definitions(test_service_extra PRIVATE NIPC_INTERNAL_TESTING=1)
    add_test(NAME test_service_extra COMMAND test_service_extra)
    set_tests_properties(test_service_extra PROPERTIES TIMEOUT 120)

    add_executable(test_service_payload_limits tests/fixtures/c/test_service_payload_limits.c)
    target_link_libraries(test_service_payload_limits PRIVATE
        netipc_service netipc_shm netipc_uds netipc_protocol Threads::Threads
    )
    target_compile_definitions(test_service_payload_limits PRIVATE NIPC_INTERNAL_TESTING=1)
    add_test(NAME test_service_payload_limits COMMAND test_service_payload_limits)
    set_tests_properties(test_service_payload_limits PROPERTIES TIMEOUT 120)

    add_executable(test_service_method_limits tests/fixtures/c/test_service_method_limits.c)
    target_link_libraries(test_service_method_limits PRIVATE
        netipc_service netipc_shm netipc_uds netipc_protocol Threads::Threads
    )
    target_compile_definitions(test_service_method_limits PRIVATE NIPC_INTERNAL_TESTING=1)
    add_test(NAME test_service_method_limits COMMAND test_service_method_limits)
    set_tests_properties(test_service_method_limits PROPERTIES TIMEOUT 120)

    # Multi-client multi-worker server tests
    add_executable(test_multi_server tests/fixtures/c/test_multi_server.c)
    target_link_libraries(test_multi_server PRIVATE
        netipc_service netipc_shm netipc_uds netipc_protocol Threads::Threads
    )
    target_compile_definitions(test_multi_server PRIVATE NIPC_INTERNAL_TESTING=1)
    add_test(NAME test_multi_server COMMAND test_multi_server)
    set_tests_properties(test_multi_server PROPERTIES TIMEOUT 120)

    # C L2 interop binary
    add_executable(interop_service_c tests/fixtures/c/interop_service.c)
    target_link_libraries(interop_service_c PRIVATE
        netipc_service netipc_shm netipc_uds netipc_protocol Threads::Threads
    )
    target_compile_definitions(interop_service_c PRIVATE NIPC_INTERNAL_TESTING=1)

    # Stress tests (Phase H4: large-scale and stress testing)
    add_executable(test_stress tests/fixtures/c/test_stress.c)
    target_link_libraries(test_stress PRIVATE
        netipc_service netipc_shm netipc_uds netipc_protocol Threads::Threads
    )
    target_compile_definitions(test_stress PRIVATE NIPC_INTERNAL_TESTING=1)
    if(NETIPC_EXTENDED_TESTS)
        add_test(NAME test_stress COMMAND test_stress)
        set_tests_properties(test_stress PROPERTIES TIMEOUT 180)
    endif()

    # Ping-pong tests: INCREMENT + STRING_REVERSE L2 typed calls
    add_executable(test_ping_pong tests/fixtures/c/test_ping_pong.c)
    target_link_libraries(test_ping_pong PRIVATE
        netipc_service netipc_shm netipc_uds netipc_protocol Threads::Threads
    )
    target_compile_definitions(test_ping_pong PRIVATE NIPC_INTERNAL_TESTING=1)
    add_test(NAME test_ping_pong COMMAND test_ping_pong)
    set_tests_properties(test_ping_pong PROPERTIES TIMEOUT 30)

    # Chaos tests (Phase H9: transport-level and SHM chaos testing)
    add_executable(test_chaos tests/fixtures/c/test_chaos.c)
    target_link_libraries(test_chaos PRIVATE
        netipc_service netipc_shm netipc_uds netipc_protocol Threads::Threads
    )
    target_compile_definitions(test_chaos PRIVATE NIPC_INTERNAL_TESTING=1)
    # Deterministic malformed-input cases are correctness; the randomized
    # attacks run with --extended.
    add_test(NAME test_chaos COMMAND test_chaos)
    set_tests_properties(test_chaos PROPERTIES TIMEOUT 30)
    if(NETIPC_EXTENDED_TESTS)
        add_test(NAME test_chaos_extended COMMAND test_chaos --extended)
        set_tests_properties(test_chaos_extended PROPERTIES TIMEOUT 120)
    endif()

    # Hardening tests (Phase 3: security-critical edge cases)
    add_executable(test_hardening tests/fixtures/c/test_hardening.c)
    target_link_libraries(test_hardening PRIVATE
        netipc_service netipc_shm netipc_uds netipc_protocol Threads::Threads
    )
    target_compile_definitions(test_hardening PRIVATE NIPC_INTERNAL_TESTING=1)
    add_test(NAME test_hardening COMMAND test_hardening)
    set_tests_properties(test_hardening PROPERTIES TIMEOUT 120)

    # Robustness reproduction tests (SOW-0040)
    add_executable(test_robustness tests/fixtures/c/test_robustness.c)
    target_link_libraries(test_robustness PRIVATE
        netipc_service netipc_shm netipc_uds netipc_protocol Threads::Threads
    )
    target_compile_definitions(test_robustness PRIVATE NIPC_INTERNAL_TESTING=1)
    add_test(NAME test_robustness COMMAND test_robustness)
    set_tests_properties(test_robustness PROPERTIES TIMEOUT 180)
endif()

# --- Rust UDS transport tests ---------------------------------------------

if(CARGO_EXECUTABLE)
    # Rust test filters are disjoint so the entries can run in parallel.
    if(NETIPC_WINDOWS_RUNTIME)
        set(NETIPC_RUST_TRANSPORT_FILTER "transport::")
    else()
        # transport::shm:: has its own entry; framing is shared by both.
        set(NETIPC_RUST_TRANSPORT_FILTER "transport::posix::" "transport::framing::")
    endif()
    add_test(NAME test_uds_rust
        COMMAND ${CARGO_EXECUTABLE} test -- ${NETIPC_RUST_TRANSPORT_FILTER}
        WORKING_DIRECTORY "${NETIPC_RUST_CRATE_DIR}"
    )
    set_tests_properties(test_uds_rust PROPERTIES
        TIMEOUT 30
        RESOURCE_LOCK rust_posix_transport_tests
    )

    # Build the Rust interop binary
    add_custom_target(interop_uds_rs ALL
        COMMAND ${CARGO_EXECUTABLE} build --bin interop_uds
        WORKING_DIRECTORY "${NETIPC_RUST_CRATE_DIR}"
        COMMENT "Building Rust UDS interop binary"
    )

    # Rust SHM transport tests (Linux and FreeBSD)
    if(NETIPC_POSIX_SHM)
        add_test(NAME test_shm_rust
            COMMAND ${CARGO_EXECUTABLE} test transport::shm::
            WORKING_DIRECTORY "${NETIPC_RUST_CRATE_DIR}"
        )
        set_tests_properties(test_shm_rust PROPERTIES
            TIMEOUT 60
            RESOURCE_LOCK rust_posix_transport_tests
        )

        # Build the Rust SHM interop binary
        add_custom_target(interop_shm_rs ALL
            COMMAND ${CARGO_EXECUTABLE} build --bin interop_shm
            WORKING_DIRECTORY "${NETIPC_RUST_CRATE_DIR}"
            COMMENT "Building Rust SHM interop binary"
        )
    endif()

    if(NETIPC_POSIX_RUNTIME)
        # Rust typed L2 service facades
        add_test(NAME test_service_typed_rust
            COMMAND ${CARGO_EXECUTABLE} test --
                service::apps_lookup:: service::cgroups_lookup::
                service::cgroups_snapshot:: service::collection_ownership::
            WORKING_DIRECTORY "${NETIPC_RUST_CRATE_DIR}"
        )
        set_tests_properties(test_service_typed_rust PROPERTIES
            TIMEOUT 60
            RESOURCE_LOCK rust_service_tests
        )

        # Rust raw L2/L3 service tests; stress tests are #[ignore]d
        add_test(NAME test_service_rust
            COMMAND ${CARGO_EXECUTABLE} test service::raw::
            WORKING_DIRECTORY "${NETIPC_RUST_CRATE_DIR}"
        )
        set_tests_properties(test_service_rust PROPERTIES
            TIMEOUT 120
            RESOURCE_LOCK rust_service_tests
        )

        # Build the Rust L2 interop binary
        add_custom_target(interop_service_rs ALL
            COMMAND ${CARGO_EXECUTABLE} build --bin interop_service
            WORKING_DIRECTORY "${NETIPC_RUST_CRATE_DIR}"
            COMMENT "Building Rust L2 service interop binary"
        )
    endif()
endif()

# --- Go UDS transport tests ------------------------------------------------

if(GO_EXECUTABLE AND NOT NETIPC_WINDOWS_RUNTIME)
    add_test(NAME test_uds_go
        COMMAND ${CMAKE_COMMAND} -E env CGO_ENABLED=0
            ${GO_EXECUTABLE} test -count=1 -timeout=60s ./pkg/netipc/transport/posix/
        WORKING_DIRECTORY "${NETIPC_GO_PKG_DIR}"
    )
    set_tests_properties(test_uds_go PROPERTIES
        TIMEOUT 60
        RESOURCE_LOCK go_posix_transport_tests
    )

    # Build Go UDS interop binary
    add_custom_target(interop_uds_go ALL
        COMMAND ${CMAKE_COMMAND} -E env CGO_ENABLED=0
            ${GO_EXECUTABLE} build -o "${CMAKE_BINARY_DIR}/bin/interop_uds_go" ./cmd/interop_uds
        WORKING_DIRECTORY "${CMAKE_SOURCE_DIR}/tests/fixtures/go"
        COMMENT "Building Go UDS interop binary"
    )

    # Go SHM transport tests (Linux, FreeBSD amd64 and 386)
    if(NETIPC_GO_POSIX_SHM)
        add_test(NAME test_shm_go
            COMMAND ${CMAKE_COMMAND} -E env CGO_ENABLED=0
                ${GO_EXECUTABLE} test -count=1 -timeout=60s
                -run TestShm ./pkg/netipc/transport/posix/
            WORKING_DIRECTORY "${NETIPC_GO_PKG_DIR}"
        )
        set_tests_properties(test_shm_go PROPERTIES
            TIMEOUT 60
            RESOURCE_LOCK go_posix_transport_tests
        )

        # Build Go SHM interop binary
        add_custom_target(interop_shm_go ALL
            COMMAND ${CMAKE_COMMAND} -E env CGO_ENABLED=0
                ${GO_EXECUTABLE} build -o "${CMAKE_BINARY_DIR}/bin/interop_shm_go" ./cmd/interop_shm
            WORKING_DIRECTORY "${CMAKE_SOURCE_DIR}/tests/fixtures/go"
            COMMENT "Building Go SHM interop binary"
        )
    endif()

    # Go L2 service tests
    add_test(NAME test_service_go
        COMMAND ${CMAKE_COMMAND} -E env CGO_ENABLED=0
            ${GO_EXECUTABLE} test -count=1 -timeout=120s
            -run "^(TestSnapshotRoundTripUnix|TestClientNotReadyReturnsErrorUnix)$"
            ./pkg/netipc/service/cgroups/
        WORKING_DIRECTORY "${NETIPC_GO_PKG_DIR}"
    )
    set_tests_properties(test_service_go PROPERTIES
        TIMEOUT 180
        RESOURCE_LOCK go_service_tests
    )

    add_test(NAME test_ownership_go
        COMMAND ${CMAKE_COMMAND} -E env CGO_ENABLED=0
            ${GO_EXECUTABLE} test -count=1 -timeout=120s
            -run "Ownership|TerminalDispatch|CapsOverflowGrowthRetries"
            ./pkg/netipc/service/collection_ownership/ ./pkg/netipc/service/raw/
        WORKING_DIRECTORY "${NETIPC_GO_PKG_DIR}"
    )
    set_tests_properties(test_ownership_go PROPERTIES
        TIMEOUT 180
        RESOURCE_LOCK go_service_tests
    )

    # Build Go L2 interop binary
    add_custom_target(interop_service_go ALL
        COMMAND ${CMAKE_COMMAND} -E env CGO_ENABLED=0
            ${GO_EXECUTABLE} build -o "${CMAKE_BINARY_DIR}/bin/interop_service_go" ./cmd/interop_service
        WORKING_DIRECTORY "${CMAKE_SOURCE_DIR}/tests/fixtures/go"
        COMMENT "Building Go L2 service interop binary"
    )
endif()

# --- Cross-language UDS interop tests -------------------------------------

if(NOT NETIPC_WINDOWS_RUNTIME AND CARGO_EXECUTABLE)
    set(INTEROP_UDS_RS "${NETIPC_RUST_CRATE_DIR}/target/debug/interop_uds")
    set(INTEROP_UDS_GO "${CMAKE_BINARY_DIR}/bin/interop_uds_go")

    add_test(NAME test_uds_interop
        COMMAND bash "${CMAKE_SOURCE_DIR}/tests/test_uds_interop.sh"
        WORKING_DIRECTORY "${CMAKE_SOURCE_DIR}"
    )
    set_tests_properties(test_uds_interop PROPERTIES
        TIMEOUT 60
        ENVIRONMENT "INTEROP_UDS_C=$<TARGET_FILE:interop_uds_c>;INTEROP_UDS_RS=${INTEROP_UDS_RS};INTEROP_UDS_GO=${INTEROP_UDS_GO}"
    )
endif()

# --- Cross-language SHM interop tests (Linux and FreeBSD) ------------------

if(NETIPC_POSIX_SHM AND CARGO_EXECUTABLE)
    set(INTEROP_SHM_RS "${NETIPC_RUST_CRATE_DIR}/target/debug/interop_shm")
    set(INTEROP_SHM_GO "${CMAKE_BINARY_DIR}/bin/interop_shm_go")

    add_test(NAME test_shm_interop
        COMMAND bash "${CMAKE_SOURCE_DIR}/tests/test_shm_interop.sh"
        WORKING_DIRECTORY "${CMAKE_SOURCE_DIR}"
    )
    set_tests_properties(test_shm_interop PROPERTIES
        TIMEOUT 60
        ENVIRONMENT "INTEROP_SHM_C=$<TARGET_FILE:interop_shm_c>;INTEROP_SHM_RS=${INTEROP_SHM_RS};INTEROP_SHM_GO=${INTEROP_SHM_GO}"
    )

    if(GO_EXECUTABLE AND CMAKE_SYSTEM_NAME STREQUAL "Linux")
        add_test(NAME test_shm_full_backing_store
            COMMAND bash "${CMAKE_SOURCE_DIR}/tests/test_shm_full_backing_store.sh"
            WORKING_DIRECTORY "${CMAKE_SOURCE_DIR}"
        )
        set_tests_properties(test_shm_full_backing_store PROPERTIES
            TIMEOUT 60
            RESOURCE_LOCK shm_full_backing_store
            SKIP_RETURN_CODE 77
            ENVIRONMENT "INTEROP_SHM_C=$<TARGET_FILE:interop_shm_c>;INTEROP_SHM_RS=${INTEROP_SHM_RS};INTEROP_SHM_GO=${INTEROP_SHM_GO}"
        )
    endif()
endif()

# --- Cross-language L2 service interop tests --------------------------------

if(NETIPC_POSIX_RUNTIME AND CARGO_EXECUTABLE)
    set(INTEROP_SVC_RS "${NETIPC_RUST_CRATE_DIR}/target/debug/interop_service")
    set(INTEROP_SVC_GO "${CMAKE_BINARY_DIR}/bin/interop_service_go")

    add_test(NAME test_service_interop
        COMMAND bash "${CMAKE_SOURCE_DIR}/tests/test_service_interop.sh"
        WORKING_DIRECTORY "${CMAKE_SOURCE_DIR}"
    )
    set_tests_properties(test_service_interop PROPERTIES
        TIMEOUT 120
        ENVIRONMENT "INTEROP_SVC_C=$<TARGET_FILE:interop_service_c>;INTEROP_SVC_RS=${INTEROP_SVC_RS};INTEROP_SVC_GO=${INTEROP_SVC_GO}"
    )

    if(NETIPC_EXTENDED_TESTS)
        add_test(NAME test_lookup_scale_interop
            COMMAND bash "${CMAKE_SOURCE_DIR}/tests/test_lookup_scale_interop.sh"
            WORKING_DIRECTORY "${CMAKE_SOURCE_DIR}"
        )
        set_tests_properties(test_lookup_scale_interop PROPERTIES
            TIMEOUT 180
            ENVIRONMENT "INTEROP_SVC_C=$<TARGET_FILE:interop_service_c>;INTEROP_SVC_RS=${INTEROP_SVC_RS};INTEROP_SVC_GO=${INTEROP_SVC_GO};NIPC_LOOKUP_SCALE_ITEMS=8192"
        )
    endif()
endif()

# --- L3 cache tests ---------------------------------------------------------

if(NETIPC_POSIX_RUNTIME)
    add_executable(test_cache tests/fixtures/c/test_cache.c)
    target_link_libraries(test_cache PRIVATE
        netipc_service netipc_shm netipc_uds netipc_protocol Threads::Threads
    )
    target_compile_definitions(test_cache PRIVATE NIPC_INTERNAL_TESTING=1)
    add_test(NAME test_cache COMMAND test_cache)
    set_tests_properties(test_cache PROPERTIES TIMEOUT 120)

    # C L3 interop binary
    add_executable(interop_cache_c tests/fixtures/c/interop_cache.c)
    target_link_libraries(interop_cache_c PRIVATE
        netipc_service netipc_shm netipc_uds netipc_protocol Threads::Threads
    )
    target_compile_definitions(interop_cache_c PRIVATE NIPC_INTERNAL_TESTING=1)
endif()

# --- Rust L3 cache tests ---------------------------------------------------

if(CARGO_EXECUTABLE AND NETIPC_POSIX_RUNTIME)
    # Build the Rust L3 interop binary
    add_custom_target(interop_cache_rs ALL
        COMMAND ${CARGO_EXECUTABLE} build --bin interop_cache
        WORKING_DIRECTORY "${NETIPC_RUST_CRATE_DIR}"
        COMMENT "Building Rust L3 cache interop binary"
    )
endif()

# --- Go L3 cache tests -----------------------------------------------------

if(GO_EXECUTABLE AND NOT NETIPC_WINDOWS_RUNTIME)
    # Go L3 cache tests (in same package as L2)
    add_test(NAME test_cache_go
        COMMAND ${CMAKE_COMMAND} -E env CGO_ENABLED=0
            ${GO_EXECUTABLE} test -count=1 -timeout=120s
            -run "^TestCacheRoundTripUnix$" ./pkg/netipc/service/cgroups/
        WORKING_DIRECTORY "${NETIPC_GO_PKG_DIR}"
    )
    set_tests_properties(test_cache_go PROPERTIES
        TIMEOUT 180
        RESOURCE_LOCK go_service_tests
    )

    # Build Go L3 interop binary
    add_custom_target(interop_cache_go ALL
        COMMAND ${CMAKE_COMMAND} -E env CGO_ENABLED=0
            ${GO_EXECUTABLE} build -o "${CMAKE_BINARY_DIR}/bin/interop_cache_go" ./cmd/interop_cache
        WORKING_DIRECTORY "${CMAKE_SOURCE_DIR}/tests/fixtures/go"
        COMMENT "Building Go L3 cache interop binary"
    )
endif()

# --- Go stress tests (Phase H4) ---------------------------------------------

if(GO_EXECUTABLE AND NOT NETIPC_WINDOWS_RUNTIME AND NETIPC_EXTENDED_TESTS)
    add_test(NAME test_stress_go
        COMMAND ${CMAKE_COMMAND} -E env CGO_ENABLED=0
            ${GO_EXECUTABLE} test -count=1 -timeout=180s -tags netipc_extended
            -run "^TestStress" ./pkg/netipc/service/raw/
        WORKING_DIRECTORY "${NETIPC_GO_PKG_DIR}"
    )
    set_tests_properties(test_stress_go PROPERTIES
        TIMEOUT 240
        RESOURCE_LOCK go_service_tests
    )
endif()

# --- Rust stress tests (Phase H4) -------------------------------------------

if(CARGO_EXECUTABLE AND NETIPC_POSIX_RUNTIME AND NETIPC_EXTENDED_TESTS)
    add_test(NAME test_stress_rust
        COMMAND ${CARGO_EXECUTABLE} test test_stress -- --ignored --test-threads=1
        WORKING_DIRECTORY "${NETIPC_RUST_CRATE_DIR}"
    )
    set_tests_properties(test_stress_rust PROPERTIES
        TIMEOUT 240
        RESOURCE_LOCK rust_service_tests
    )
endif()

# --- Cross-language L2 service SHM interop tests (Linux and FreeBSD) --------

if(NETIPC_POSIX_SHM AND CARGO_EXECUTABLE)
    add_test(NAME test_service_shm_interop
        COMMAND bash "${CMAKE_SOURCE_DIR}/tests/test_service_shm_interop.sh"
        WORKING_DIRECTORY "${CMAKE_SOURCE_DIR}"
    )
    set_tests_properties(test_service_shm_interop PROPERTIES
        TIMEOUT 120
        ENVIRONMENT "INTEROP_SVC_C=$<TARGET_FILE:interop_service_c>;INTEROP_SVC_RS=${INTEROP_SVC_RS};INTEROP_SVC_GO=${INTEROP_SVC_GO}"
    )

    if(NETIPC_EXTENDED_TESTS)
        add_test(NAME test_lookup_scale_shm_interop
            COMMAND bash "${CMAKE_SOURCE_DIR}/tests/test_lookup_scale_interop.sh"
            WORKING_DIRECTORY "${CMAKE_SOURCE_DIR}"
        )
        set_tests_properties(test_lookup_scale_shm_interop PROPERTIES
            TIMEOUT 180
            ENVIRONMENT "INTEROP_SVC_C=$<TARGET_FILE:interop_service_c>;INTEROP_SVC_RS=${INTEROP_SVC_RS};INTEROP_SVC_GO=${INTEROP_SVC_GO};NIPC_LOOKUP_SCALE_ITEMS=8192;NIPC_PROFILE=shm"
        )
    endif()
endif()

# --- Cross-language L3 cache interop tests ----------------------------------

if(NETIPC_POSIX_RUNTIME AND CARGO_EXECUTABLE)
    set(INTEROP_CACHE_RS "${NETIPC_RUST_CRATE_DIR}/target/debug/interop_cache")
    set(INTEROP_CACHE_GO "${CMAKE_BINARY_DIR}/bin/interop_cache_go")

    add_test(NAME test_cache_interop
        COMMAND bash "${CMAKE_SOURCE_DIR}/tests/test_cache_interop.sh"
        WORKING_DIRECTORY "${CMAKE_SOURCE_DIR}"
    )
    set_tests_properties(test_cache_interop PROPERTIES
        TIMEOUT 120
        ENVIRONMENT "INTEROP_CACHE_C=$<TARGET_FILE:interop_cache_c>;INTEROP_CACHE_RS=${INTEROP_CACHE_RS};INTEROP_CACHE_GO=${INTEROP_CACHE_GO}"
    )

    # SHM variant
    if(NETIPC_POSIX_SHM)
        add_test(NAME test_cache_shm_interop
            COMMAND bash "${CMAKE_SOURCE_DIR}/tests/test_cache_shm_interop.sh"
            WORKING_DIRECTORY "${CMAKE_SOURCE_DIR}"
        )
        set_tests_properties(test_cache_shm_interop PROPERTIES
            TIMEOUT 120
            ENVIRONMENT "INTEROP_CACHE_C=$<TARGET_FILE:interop_cache_c>;INTEROP_CACHE_RS=${INTEROP_CACHE_RS};INTEROP_CACHE_GO=${INTEROP_CACHE_GO}"
        )
    endif()
endif()

# --- L1 Windows Named Pipe transport tests ---------------------------------

if(NETIPC_WINDOWS_RUNTIME)
    add_executable(test_named_pipe tests/fixtures/c/test_named_pipe.c)
    target_link_libraries(test_named_pipe PRIVATE netipc_named_pipe netipc_protocol)
    target_compile_definitions(test_named_pipe PRIVATE NIPC_INTERNAL_TESTING=1)
    add_test(NAME test_named_pipe COMMAND test_named_pipe)
    set_tests_properties(test_named_pipe PROPERTIES TIMEOUT 30)

    # C Named Pipe interop binary
    add_executable(interop_named_pipe_c tests/fixtures/c/interop_named_pipe.c)
    target_link_libraries(interop_named_pipe_c PRIVATE netipc_named_pipe netipc_protocol)
endif()

# --- Rust Named Pipe transport (Windows) -----------------------------------

if(CARGO_EXECUTABLE AND NETIPC_WINDOWS_RUNTIME)
    add_custom_target(interop_named_pipe_rs ALL
        COMMAND ${CARGO_EXECUTABLE} build --bin interop_named_pipe
        WORKING_DIRECTORY "${NETIPC_RUST_CRATE_DIR}"
        COMMENT "Building Rust Named Pipe interop binary"
    )
endif()

# --- Go Named Pipe transport (Windows) ------------------------------------

if(GO_EXECUTABLE AND NETIPC_WINDOWS_RUNTIME)
    add_test(NAME test_named_pipe_go
        COMMAND ${GO_EXECUTABLE} test -count=1 -timeout=60s
            ./pkg/netipc/transport/windows/
        WORKING_DIRECTORY "${NETIPC_GO_PKG_DIR}"
    )
    set_tests_properties(test_named_pipe_go PROPERTIES
        TIMEOUT 60
        ENVIRONMENT "CGO_ENABLED=0"
    )

    add_test(NAME test_service_win_go
        COMMAND ${GO_EXECUTABLE} test -count=1 -timeout=120s
            -run "^(TestWin(Client|Call|Retry|Handler|Status|Increment|StringReverse|Mixed|NonRequest|IsErrorHelpers))"
            ./pkg/netipc/service/cgroups/
        WORKING_DIRECTORY "${NETIPC_GO_PKG_DIR}"
    )
    set_tests_properties(test_service_win_go PROPERTIES
        TIMEOUT 180
        RESOURCE_LOCK go_windows_service_tests
        ENVIRONMENT "CGO_ENABLED=0"
    )

    add_test(NAME test_cache_win_go
        COMMAND ${GO_EXECUTABLE} test -count=1 -timeout=120s
            -run ^TestWinCache
            ./pkg/netipc/service/cgroups/
        WORKING_DIRECTORY "${NETIPC_GO_PKG_DIR}"
    )
    set_tests_properties(test_cache_win_go PROPERTIES
        TIMEOUT 180
        RESOURCE_LOCK go_windows_service_tests
        ENVIRONMENT "CGO_ENABLED=0"
    )

    # Build Go Named Pipe interop binary
    add_custom_target(interop_named_pipe_go ALL
        COMMAND ${CMAKE_COMMAND} -E env CGO_ENABLED=0
            ${GO_EXECUTABLE} build -o "${CMAKE_BINARY_DIR}/bin/interop_named_pipe_go.exe"
            ./cmd/interop_named_pipe
        WORKING_DIRECTORY "${CMAKE_SOURCE_DIR}/tests/fixtures/go"
        COMMENT "Building Go Named Pipe interop binary"
    )
endif()

# --- Cross-language Named Pipe interop tests (Windows) ---------------------

if(NETIPC_WINDOWS_RUNTIME AND CARGO_EXECUTABLE)
    set(INTEROP_NP_RS "${NETIPC_RUST_CRATE_DIR}/target/debug/interop_named_pipe.exe")
    set(INTEROP_NP_GO "${CMAKE_BINARY_DIR}/bin/interop_named_pipe_go.exe")

    add_test(NAME test_named_pipe_interop
        COMMAND bash "${CMAKE_SOURCE_DIR}/tests/test_named_pipe_interop.sh"
        WORKING_DIRECTORY "${CMAKE_SOURCE_DIR}"
    )
    set_tests_properties(test_named_pipe_interop PROPERTIES
        TIMEOUT 60
        ENVIRONMENT "INTEROP_NP_C=$<TARGET_FILE:interop_named_pipe_c>;INTEROP_NP_RS=${INTEROP_NP_RS};INTEROP_NP_GO=${INTEROP_NP_GO}"
    )
endif()

# --- L1 Windows SHM transport tests ----------------------------------------

if(NETIPC_WINDOWS_RUNTIME)
    add_executable(test_win_shm tests/fixtures/c/test_win_shm.c)
    target_link_libraries(test_win_shm PRIVATE netipc_win_shm netipc_named_pipe netipc_protocol)
    target_compile_definitions(test_win_shm PRIVATE NIPC_INTERNAL_TESTING=1)
    add_test(NAME test_win_shm COMMAND test_win_shm)
    set_tests_properties(test_win_shm PROPERTIES TIMEOUT 30)

    add_executable(test_win_service tests/fixtures/c/test_win_service.c)
    target_link_libraries(test_win_service PRIVATE
        netipc_service_win netipc_win_shm netipc_named_pipe netipc_protocol
    )
    target_compile_definitions(test_win_service PRIVATE NIPC_INTERNAL_TESTING=1)
    add_test(NAME test_win_service COMMAND test_win_service)
    set_tests_properties(test_win_service PROPERTIES
        TIMEOUT 120
        RUN_SERIAL TRUE
    )

    add_executable(test_win_service_extra tests/fixtures/c/test_win_service_extra.c)
    target_link_libraries(test_win_service_extra PRIVATE
        netipc_service_win netipc_win_shm netipc_named_pipe netipc_protocol
    )
    target_include_directories(test_win_service_extra PRIVATE
        src/libnetdata/netipc/src/service
    )
    target_compile_definitions(test_win_service_extra PRIVATE NIPC_INTERNAL_TESTING=1)
    add_test(NAME test_win_service_extra COMMAND test_win_service_extra)
    set_tests_properties(test_win_service_extra PROPERTIES
        TIMEOUT 600
        RUN_SERIAL TRUE
    )

    add_executable(test_win_service_payload_limits tests/fixtures/c/test_win_service_payload_limits.c)
    target_link_libraries(test_win_service_payload_limits PRIVATE
        netipc_service_win netipc_win_shm netipc_named_pipe netipc_protocol
    )
    target_compile_definitions(test_win_service_payload_limits PRIVATE NIPC_INTERNAL_TESTING=1)
    add_test(NAME test_win_service_payload_limits COMMAND test_win_service_payload_limits)
    set_tests_properties(test_win_service_payload_limits PROPERTIES
        TIMEOUT 120
        RUN_SERIAL TRUE
    )

    # Robustness reproduction tests (SOW-0040)
    add_executable(test_win_robustness tests/fixtures/c/test_win_robustness.c)
    target_link_libraries(test_win_robustness PRIVATE
        netipc_service_win netipc_win_shm netipc_named_pipe netipc_protocol
    )
    target_compile_definitions(test_win_robustness PRIVATE NIPC_INTERNAL_TESTING=1)
    add_test(NAME test_win_robustness COMMAND test_win_robustness)
    set_tests_properties(test_win_robustness PROPERTIES
        TIMEOUT 180
        RUN_SERIAL TRUE
    )

    # Windows C guard executables: deterministic service-side and
    # client-side guard paths, kept apart from test_win_service_extra.
    # They run in CTest so they are validated with every change, not only
    # by the coverage script.
    add_executable(test_win_service_guards tests/fixtures/c/test_win_service_guards.c)
    target_link_libraries(test_win_service_guards PRIVATE
        netipc_service_win netipc_win_shm netipc_named_pipe netipc_protocol
    )
    target_compile_definitions(test_win_service_guards PRIVATE NIPC_INTERNAL_TESTING=1)
    add_test(NAME test_win_service_guards COMMAND test_win_service_guards)
    set_tests_properties(test_win_service_guards PROPERTIES
        TIMEOUT 120
        RUN_SERIAL TRUE
    )

    add_executable(test_win_service_guards_extra tests/fixtures/c/test_win_service_guards_extra.c)
    target_link_libraries(test_win_service_guards_extra PRIVATE
        netipc_service_win netipc_win_shm netipc_named_pipe netipc_protocol
    )
    target_compile_definitions(test_win_service_guards_extra PRIVATE NIPC_INTERNAL_TESTING=1)
    add_test(NAME test_win_service_guards_extra COMMAND test_win_service_guards_extra)
    set_tests_properties(test_win_service_guards_extra PROPERTIES
        TIMEOUT 120
        RUN_SERIAL TRUE
    )

    add_executable(test_win_stress tests/fixtures/c/test_win_stress.c)
    target_link_libraries(test_win_stress PRIVATE
        netipc_service_win netipc_win_shm netipc_named_pipe netipc_protocol
    )
    target_compile_definitions(test_win_stress PRIVATE NIPC_INTERNAL_TESTING=1)
    if(NETIPC_EXTENDED_TESTS)
        add_test(NAME test_win_stress COMMAND test_win_stress)
        set_tests_properties(test_win_stress PROPERTIES TIMEOUT 120)
    endif()

    # C Windows SHM interop binary
    add_executable(interop_win_shm_c tests/fixtures/c/interop_win_shm.c)
    target_link_libraries(interop_win_shm_c PRIVATE netipc_win_shm netipc_named_pipe netipc_protocol)
endif()

# --- Rust Windows SHM transport (Windows) -----------------------------------

if(CARGO_EXECUTABLE AND NETIPC_WINDOWS_RUNTIME)
    add_custom_target(interop_win_shm_rs ALL
        COMMAND ${CARGO_EXECUTABLE} build --bin interop_win_shm
        WORKING_DIRECTORY "${NETIPC_RUST_CRATE_DIR}"
        COMMENT "Building Rust Windows SHM interop binary"
    )
endif()

# --- Go Windows SHM transport (Windows) ------------------------------------

if(GO_EXECUTABLE AND NETIPC_WINDOWS_RUNTIME)
    # Build Go Windows SHM interop binary
    add_custom_target(interop_win_shm_go ALL
        COMMAND ${CMAKE_COMMAND} -E env CGO_ENABLED=0
            ${GO_EXECUTABLE} build -o "${CMAKE_BINARY_DIR}/bin/interop_win_shm_go.exe"
            ./cmd/interop_win_shm
        WORKING_DIRECTORY "${CMAKE_SOURCE_DIR}/tests/fixtures/go"
        COMMENT "Building Go Windows SHM interop binary"
    )
endif()

# --- Cross-language Windows SHM interop tests (Windows) ---------------------

if(NETIPC_WINDOWS_RUNTIME AND CARGO_EXECUTABLE)
    set(INTEROP_WIN_SHM_RS "${NETIPC_RUST_CRATE_DIR}/target/debug/interop_win_shm.exe")
    set(INTEROP_WIN_SHM_GO "${CMAKE_BINARY_DIR}/bin/interop_win_shm_go.exe")

    add_test(NAME test_win_shm_interop
        COMMAND bash "${CMAKE_SOURCE_DIR}/tests/test_win_shm_interop.sh"
        WORKING_DIRECTORY "${CMAKE_SOURCE_DIR}"
    )
    set_tests_properties(test_win_shm_interop PROPERTIES
        TIMEOUT 60
        ENVIRONMENT "INTEROP_WIN_SHM_C=$<TARGET_FILE:interop_win_shm_c>;INTEROP_WIN_SHM_RS=${INTEROP_WIN_SHM_RS};INTEROP_WIN_SHM_GO=${INTEROP_WIN_SHM_GO}"
    )
endif()

# --- Windows L2 service interop binaries -----------------------------------

if(NETIPC_WINDOWS_RUNTIME)
    # C Windows L2 interop binary
    add_executable(interop_service_win_c tests/fixtures/c/interop_service_win.c)
    target_link_libraries(interop_service_win_c PRIVATE
        netipc_service_win netipc_win_shm netipc_named_pipe netipc_protocol
    )
    target_compile_definitions(interop_service_win_c PRIVATE NIPC_INTERNAL_TESTING=1)

    # C Windows L3 cache interop binary
    add_executable(interop_cache_win_c tests/fixtures/c/interop_cache_win.c)
    target_link_libraries(interop_cache_win_c PRIVATE
        netipc_service_win netipc_win_shm netipc_named_pipe netipc_protocol
    )
    target_compile_definitions(interop_cache_win_c PRIVATE NIPC_INTERNAL_TESTING=1)
endif()

# --- Rust Windows L2/L3 interop binaries ------------------------------------

if(CARGO_EXECUTABLE AND NETIPC_WINDOWS_RUNTIME)
    add_custom_target(interop_service_win_rs ALL
        COMMAND ${CARGO_EXECUTABLE} build --bin interop_service_win
        WORKING_DIRECTORY "${NETIPC_RUST_CRATE_DIR}"
        COMMENT "Building Rust Windows L2 service interop binary"
    )

    add_custom_target(interop_cache_win_rs ALL
        COMMAND ${CARGO_EXECUTABLE} build --bin interop_cache_win
        WORKING_DIRECTORY "${NETIPC_RUST_CRATE_DIR}"
        COMMENT "Building Rust Windows L3 cache interop binary"
    )
endif()

# --- Go Windows L2/L3 interop binaries -------------------------------------

if(GO_EXECUTABLE AND NETIPC_WINDOWS_RUNTIME)
    add_custom_target(interop_service_win_go ALL
        COMMAND ${CMAKE_COMMAND} -E env CGO_ENABLED=0
            ${GO_EXECUTABLE} build -o "${CMAKE_BINARY_DIR}/bin/interop_service_win_go.exe"
            ./cmd/interop_service_win
        WORKING_DIRECTORY "${CMAKE_SOURCE_DIR}/tests/fixtures/go"
        COMMENT "Building Go Windows L2 service interop binary"
    )

    add_custom_target(interop_cache_win_go ALL
        COMMAND ${CMAKE_COMMAND} -E env CGO_ENABLED=0
            ${GO_EXECUTABLE} build -o "${CMAKE_BINARY_DIR}/bin/interop_cache_win_go.exe"
            ./cmd/interop_cache_win
        WORKING_DIRECTORY "${CMAKE_SOURCE_DIR}/tests/fixtures/go"
        COMMENT "Building Go Windows L3 cache interop binary"
    )
endif()

# --- Cross-language Windows L2 service interop tests ------------------------

if(NETIPC_WINDOWS_RUNTIME AND CARGO_EXECUTABLE)
    set(INTEROP_SVC_WIN_RS "${NETIPC_RUST_CRATE_DIR}/target/debug/interop_service_win.exe")
    set(INTEROP_SVC_WIN_GO "${CMAKE_BINARY_DIR}/bin/interop_service_win_go.exe")

    add_test(NAME test_service_win_interop
        COMMAND bash "${CMAKE_SOURCE_DIR}/tests/test_service_win_interop.sh"
        WORKING_DIRECTORY "${CMAKE_SOURCE_DIR}"
    )
    set_tests_properties(test_service_win_interop PROPERTIES
        TIMEOUT 120
        RESOURCE_LOCK win_service_interop_tests
        ENVIRONMENT "INTEROP_SVC_C=$<TARGET_FILE:interop_service_win_c>;INTEROP_SVC_RS=${INTEROP_SVC_WIN_RS};INTEROP_SVC_GO=${INTEROP_SVC_WIN_GO}"
    )

    # SHM variant
    add_test(NAME test_service_win_shm_interop
        COMMAND bash "${CMAKE_SOURCE_DIR}/tests/test_service_win_shm_interop.sh"
        WORKING_DIRECTORY "${CMAKE_SOURCE_DIR}"
    )
    set_tests_properties(test_service_win_shm_interop PROPERTIES
        TIMEOUT 120
        RESOURCE_LOCK win_service_interop_tests
        ENVIRONMENT "INTEROP_SVC_C=$<TARGET_FILE:interop_service_win_c>;INTEROP_SVC_RS=${INTEROP_SVC_WIN_RS};INTEROP_SVC_GO=${INTEROP_SVC_WIN_GO}"
    )

    if(NETIPC_EXTENDED_TESTS)
        add_test(NAME test_lookup_scale_win_interop
            COMMAND bash "${CMAKE_SOURCE_DIR}/tests/test_lookup_scale_win_interop.sh"
            WORKING_DIRECTORY "${CMAKE_SOURCE_DIR}"
        )
        set_tests_properties(test_lookup_scale_win_interop PROPERTIES
            TIMEOUT 1800
            RESOURCE_LOCK win_service_interop_tests
            ENVIRONMENT "INTEROP_SVC_C=$<TARGET_FILE:interop_service_win_c>;INTEROP_SVC_RS=${INTEROP_SVC_WIN_RS};INTEROP_SVC_GO=${INTEROP_SVC_WIN_GO};NIPC_LOOKUP_SCALE_ITEMS=8192"
        )
    endif()

    if(NETIPC_EXTENDED_TESTS)
        add_test(NAME test_lookup_scale_win_shm_interop
            COMMAND bash "${CMAKE_SOURCE_DIR}/tests/test_lookup_scale_win_shm_interop.sh"
            WORKING_DIRECTORY "${CMAKE_SOURCE_DIR}"
        )
        set_tests_properties(test_lookup_scale_win_shm_interop PROPERTIES
            TIMEOUT 1800
            RESOURCE_LOCK win_service_interop_tests
            ENVIRONMENT "INTEROP_SVC_C=$<TARGET_FILE:interop_service_win_c>;INTEROP_SVC_RS=${INTEROP_SVC_WIN_RS};INTEROP_SVC_GO=${INTEROP_SVC_WIN_GO};NIPC_LOOKUP_SCALE_ITEMS=8192"
        )
    endif()
endif()

# --- Cross-language Windows L3 cache interop tests --------------------------

if(NETIPC_WINDOWS_RUNTIME AND CARGO_EXECUTABLE)
    set(INTEROP_CACHE_WIN_RS "${NETIPC_RUST_CRATE_DIR}/target/debug/interop_cache_win.exe")
    set(INTEROP_CACHE_WIN_GO "${CMAKE_BINARY_DIR}/bin/interop_cache_win_go.exe")

    add_test(NAME test_cache_win_interop
        COMMAND bash "${CMAKE_SOURCE_DIR}/tests/test_cache_win_interop.sh"
        WORKING_DIRECTORY "${CMAKE_SOURCE_DIR}"
    )
    set_tests_properties(test_cache_win_interop PROPERTIES
        TIMEOUT 120
        RESOURCE_LOCK win_cache_interop_tests
        ENVIRONMENT "INTEROP_CACHE_C=$<TARGET_FILE:interop_cache_win_c>;INTEROP_CACHE_RS=${INTEROP_CACHE_WIN_RS};INTEROP_CACHE_GO=${INTEROP_CACHE_WIN_GO}"
    )

    # SHM variant
    add_test(NAME test_cache_win_shm_interop
        COMMAND bash "${CMAKE_SOURCE_DIR}/tests/test_cache_win_shm_interop.sh"
        WORKING_DIRECTORY "${CMAKE_SOURCE_DIR}"
    )
    set_tests_properties(test_cache_win_shm_interop PROPERTIES
        TIMEOUT 120
        RESOURCE_LOCK win_cache_interop_tests
        ENVIRONMENT "INTEROP_CACHE_C=$<TARGET_FILE:interop_cache_win_c>;INTEROP_CACHE_RS=${INTEROP_CACHE_WIN_RS};INTEROP_CACHE_GO=${INTEROP_CACHE_WIN_GO}"
    )
endif()

# --- Benchmarks (Phase 13) ------------------------------------------------
# POSIX benchmarks cover the SHM profiles, so they build where SHM does.

if(NETIPC_POSIX_SHM)
    # C benchmark binary
    add_executable(bench_posix_c bench/drivers/c/bench_posix.c)
    target_include_directories(bench_posix_c PRIVATE
        "${CMAKE_SOURCE_DIR}/tests/fixtures/c")
    target_link_libraries(bench_posix_c PRIVATE
        netipc_service netipc_shm netipc_uds netipc_protocol Threads::Threads m
    )
    target_compile_definitions(bench_posix_c PRIVATE NIPC_INTERNAL_TESTING=1)
    target_compile_options(bench_posix_c PRIVATE -O2)
endif()

# Rust benchmark binary (release build for accurate performance)
if(CARGO_EXECUTABLE AND NETIPC_POSIX_SHM)
    add_custom_target(bench_posix_rs
        COMMAND ${CARGO_EXECUTABLE} build --release --bin bench_posix
        WORKING_DIRECTORY "${NETIPC_RUST_CRATE_DIR}"
        COMMENT "Building Rust benchmark binary (release)"
    )
endif()

# Go benchmark binary
if(GO_EXECUTABLE AND NETIPC_POSIX_SHM)
    add_custom_target(bench_posix_go ALL
        COMMAND ${CMAKE_COMMAND} -E env CGO_ENABLED=0
            ${GO_EXECUTABLE} build -o "${CMAKE_BINARY_DIR}/bin/bench_posix_go" .
        WORKING_DIRECTORY "${CMAKE_SOURCE_DIR}/bench/drivers/go"
        COMMENT "Building Go benchmark binary"
    )
endif()

# Benchmark runner (not CTest — too slow for CI)
if(NETIPC_POSIX_SHM)
    add_custom_target(run-posix-bench
        COMMAND bash "${CMAKE_SOURCE_DIR}/tests/run-posix-bench.sh"
        WORKING_DIRECTORY "${CMAKE_SOURCE_DIR}"
        COMMENT "Running full POSIX benchmark suite"
        DEPENDS bench_posix_c
    )

    add_custom_target(generate-benchmarks-posix
        COMMAND bash "${CMAKE_SOURCE_DIR}/tests/generate-benchmarks-posix.sh"
        WORKING_DIRECTORY "${CMAKE_SOURCE_DIR}"
        COMMENT "Generating benchmarks-posix.md from CSV data"
    )
endif()

# --- Windows Benchmarks ---------------------------------------------------

if(NETIPC_WINDOWS_RUNTIME)
    # C Windows benchmark binary
    add_executable(bench_windows_c bench/drivers/c/bench_windows.c)
    target_link_libraries(bench_windows_c PRIVATE
        netipc_service_win netipc_named_pipe netipc_win_shm netipc_protocol
    )
    target_compile_definitions(bench_windows_c PRIVATE NIPC_INTERNAL_TESTING=1)
    target_compile_options(bench_windows_c PRIVATE -O2)

    # Rust Windows benchmark binary (release build for accurate performance)
    if(CARGO_EXECUTABLE)
        add_custom_target(bench_windows_rs
            COMMAND ${CARGO_EXECUTABLE} build --release --bin bench_windows
            WORKING_DIRECTORY "${NETIPC_RUST_CRATE_DIR}"
            COMMENT "Building Rust Windows benchmark binary (release)"
        )
    endif()

    # Go Windows benchmark binary
    if(GO_EXECUTABLE)
        add_custom_target(bench_windows_go ALL
            COMMAND ${CMAKE_COMMAND} -E env CGO_ENABLED=0
                ${GO_EXECUTABLE} build -o "${CMAKE_BINARY_DIR}/bin/bench_windows_go.exe" .
            WORKING_DIRECTORY "${CMAKE_SOURCE_DIR}/bench/drivers/go"
            COMMENT "Building Go Windows benchmark binary"
        )
    endif()

    add_custom_target(run-windows-bench
        COMMAND bash "${CMAKE_SOURCE_DIR}/tests/run-windows-bench.sh"
        WORKING_DIRECTORY "${CMAKE_SOURCE_DIR}"
        COMMENT "Running full Windows benchmark suite"
        DEPENDS bench_windows_c
    )

    add_custom_target(generate-benchmarks-windows
        COMMAND bash "${CMAKE_SOURCE_DIR}/tests/generate-benchmarks-windows.sh"
        WORKING_DIRECTORY "${CMAKE_SOURCE_DIR}"
        COMMENT "Generating benchmarks-windows.md from CSV data"
    )
endif()
