import org.jetbrains.kotlin.gradle.dsl.JvmDefaultMode
import org.jetbrains.kotlin.gradle.dsl.JvmTarget

plugins {
    id("org.jetbrains.kotlin.jvm") version "2.4.21"
    id("org.jetbrains.intellij.platform") version "2.20.1"
}

group = "kaalang"

version = "0.4.0"

repositories {
    mavenCentral()
    intellijPlatform { defaultRepositories() }
}

dependencies {
    intellijPlatform {
        rustRover("2026.3.1.1")
        bundledPlugins("com.jetbrains.rust", "com.intellij.modules.jcef")
        bundledModules(
            "intellij.rustrover.common",
            "intellij.rustrover.core",
            "intellij.platform.ui.jcef",
            "intellij.libraries.jcef",
            "intellij.libraries.jackson.databind",
        )
        pluginVerifier("1.411")
    }
    testImplementation(kotlin("test"))
}

kotlin {
    compilerOptions {
        jvmTarget = JvmTarget.JVM_25
        // Platform interfaces implement their default methods themselves.
        jvmDefault = JvmDefaultMode.NO_COMPATIBILITY
    }
}

intellijPlatform {
    buildSearchableOptions = false
    pluginConfiguration {
        ideaVersion {
            sinceBuild = "263"
            // The Rust plugin's classes the plugin calls carry no compatibility promise.
            untilBuild = "263.*"
        }
    }
    pluginVerification { ides { current() } }
}

tasks {
    // The shared page and the bindings, which `just wasm build` builds.
    processResources {
        from("../page") {
            include("*.js", "*.mjs", "page.css")
            into("web/page")
        }
        from("../../target/wasm/web") {
            include("kaalang_js.js", "kaalang_js_bg.wasm")
            into("web/wasm")
        }
        from("src/main/web") { into("web") }
        // The icon every supported IDE shows for the diagram, which is also the plugin's.
        from("../icon.svg") {
            into("icons")
            rename { "kaalang.svg" }
        }
        from("../icon.svg") {
            into("META-INF")
            rename { "pluginIcon.svg" }
        }
    }

    test { useJUnitPlatform() }
}
