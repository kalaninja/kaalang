import org.jetbrains.kotlin.gradle.dsl.JvmDefaultMode
import org.jetbrains.kotlin.gradle.dsl.JvmTarget

plugins {
    id("org.jetbrains.kotlin.jvm") version "2.4.21"
    id("org.jetbrains.intellij.platform") version "2.20.1"
    // Fills the change notes with this version's section of CHANGELOG.md.
    id("org.jetbrains.changelog") version "2.5.0"
}

group = "kaalang"

version = "0.1.0"

repositories {
    mavenCentral()
    intellijPlatform { defaultRepositories() }
}

dependencies {
    intellijPlatform {
        rustRover("2026.3.2")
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

changelog {
    // A release of the plugin is tagged `rustrover-v<version>`.
    versionPrefix = "rustrover-v"
    repositoryUrl = "https://github.com/kalaninja/kaalang"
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
        // The icon every supported IDE shows for the diagram.
        from("../assets/diagram-icon.svg") {
            into("icons")
            rename { "kaalang.svg" }
        }
        // A dark theme takes the _dark one, in its icon grey.
        from("../assets/diagram-icon.svg") {
            into("icons")
            rename { "kaalang_dark.svg" }
            filter { it.replace("#6C707E", "#CED0D6") }
        }
        from("../assets/plugin-icon.svg") {
            into("META-INF")
            rename { "pluginIcon.svg" }
        }
    }

    prepareSandbox {
        from(
            files("../assets/THIRD-PARTY-NOTICES.txt", "../../LICENSE-MIT", "../../LICENSE-APACHE"),
        ) {
            into(pluginName)
        }
    }

    test { useJUnitPlatform() }

    // publishPlugin takes the signed zip only when signPlugin ran in the same build,
    // and the unsigned one when it was up to date; without a key it fails instead.
    publishPlugin { archiveFiles.setFrom(signPlugin.flatMap { it.signedArchiveFile }) }

    // `-Pdistribution=<zip>` with `-x buildPlugin` signs and publishes a zip built
    // before, on a machine that builds nothing.
    signPlugin { providers.gradleProperty("distribution").orNull?.let { archiveFile = file(it) } }
}
