# Injected into SDL's own build by build.py, on top of the shared Mido fixes.
include("${CMAKE_CURRENT_LIST_DIR}/../engine/scripts/sdl.cmake")

function(masakado_replace file old new)
    file(READ "${file}" source)
    string(REPLACE "${old}" "${new}" fixed "${source}")
    if(fixed STREQUAL source)
        message(FATAL_ERROR "Review the Android fixes in ${file} before updating SDL")
    endif()
    file(WRITE "${file}" "${fixed}")
endfunction()

function(masakado_sdl_android)
    # Returning from the background, SDL rebuilds its whole renderer and drops
    # every texture. Only the surface is gone. The device belongs to the game.
    masakado_replace("${CMAKE_CURRENT_BINARY_DIR}/SDL_render_vulkan.c"
        "    if (event->type == SDL_EVENT_WINDOW_RESTORED) {
        VULKAN_HandleDeviceLost(renderer);"
        "    if (event->type == SDL_EVENT_WINDOW_RESTORED) {
        // Masakado: replace the surface and swapchain, keep the textures.
        VULKAN_IssueBatch(rendererData);
        VULKAN_WaitForGPU(rendererData);
        if (rendererData->swapchain) {
            vkDestroySwapchainKHR(rendererData->device, rendererData->swapchain, NULL);
            rendererData->swapchain = VK_NULL_HANDLE;
        }
        if (rendererData->surface) {
            vkDestroySurfaceKHR(rendererData->instance, rendererData->surface, NULL);
            rendererData->surface = VK_NULL_HANDLE;
        }
        if (!SDL_Vulkan_CreateSurface(renderer->window, rendererData->instance, NULL, &rendererData->surface) ||
            VULKAN_CreateWindowSizeDependentResources(renderer) != VK_SUCCESS) {
            SDL_LogError(SDL_LOG_CATEGORY_RENDER, \"Cannot restore the surface: %s\", SDL_GetError());
        }")

    # A custom GPU driver sits behind a Vulkan loader the game has opened.
    # The game never closes it, and SDL must not either.
    set(dir "${CMAKE_CURRENT_SOURCE_DIR}/src/video/android")
    set(copy "${CMAKE_CURRENT_BINARY_DIR}/SDL_androidvulkan.c")
    configure_file("${dir}/SDL_androidvulkan.c" "${copy}" COPYONLY)
    set(custom "SDL_GetPointerProperty(SDL_GetGlobalProperties(), \"mido.vulkan_library\", NULL)")
    masakado_replace("${copy}"
        "    _this->vulkan_config.loader_handle = SDL_LoadObject(path);"
        "    _this->vulkan_config.loader_handle = (SDL_SharedObject *)${custom};
    if (!_this->vulkan_config.loader_handle) {
        _this->vulkan_config.loader_handle = SDL_LoadObject(path);
    }")
    masakado_replace("${copy}"
        "SDL_UnloadObject(_this->vulkan_config.loader_handle);"
        "if ((void *)_this->vulkan_config.loader_handle != ${custom}) {
            SDL_UnloadObject(_this->vulkan_config.loader_handle);
        }")
    set_source_files_properties("${copy}" PROPERTIES INCLUDE_DIRECTORIES "${dir}")
    set_source_files_properties("${dir}/SDL_androidvulkan.c" PROPERTIES HEADER_FILE_ONLY ON)
    target_sources(SDL3-shared PRIVATE "${copy}")
endfunction()
cmake_language(DEFER CALL masakado_sdl_android)
