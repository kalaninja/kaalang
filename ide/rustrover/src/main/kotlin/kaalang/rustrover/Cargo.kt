package kaalang.rustrover

import com.fasterxml.jackson.databind.node.ObjectNode
import com.intellij.openapi.project.Project
import com.intellij.openapi.vfs.VirtualFile
import com.intellij.psi.PsiFile
import org.rust.cargo.project.model.CargoProjectsService
import org.rust.cargo.project.workspace.CargoWorkspace.TargetKind
import org.rust.cargo.project.workspace.PackageOrigin
import org.rust.lang.core.crate.Crate
import org.rust.lang.core.crate.asNotFake
import org.rust.lang.core.psi.ext.containingCrate
import org.rust.lang.utils.evaluation.CfgEvaluator
import org.rust.lang.utils.evaluation.ThreeValuedLogic

/** Whether RustRover reads `file` as part of a Cargo project, which gives its cfg set. */
fun analyzed(project: Project, file: VirtualFile): Boolean =
    project.getService(CargoProjectsService::class.java)?.findProjectForFile(file) != null

/** The crate RustRover reads `file` in, of the crates that include it. */
fun crateOf(file: PsiFile): Crate? = file.containingCrate.asNotFake

/**
 * The cfg set RustRover reads `crate` with, as `rustc --print cfg` prints it; empty without a
 * crate.
 */
fun cfgOf(crate: Crate?): String {
    crate ?: return ""
    val options = crate.cfgOptions
    return cfgText(
        options.nameOptions,
        options.keyValueOptions,
        crate.features.mapValues { it.value.isEnabled },
        CfgEvaluator.forCrate(crate).evaluateBuiltinTestAttr() != ThreeValuedLogic.False,
    )
}

/**
 * The version of the `kaalang` package that the package of `crate` depends on, as `Cargo.lock`
 * records it for any of its targets; null without one.
 */
fun kaalangOf(crate: Crate?): String? =
    crate?.cargoTarget?.pkg?.dependencies?.find { it.pkg.name == "kaalang" }?.pkg?.version

/**
 * A cfg set as `rustc --print cfg` prints it. `features` holds every feature's state, its
 * dependencies' `dep:` entries among them, which are no cfg; `test` counts unless RustRover reads
 * `cfg(test)` as false.
 */
fun cfgText(
    names: Set<String>,
    keyValues: Map<String, Set<String>>,
    features: Map<String, Boolean>,
    test: Boolean,
): String {
    val lines = names.toSortedSet()
    if (test) lines += "test"
    for ((key, values) in keyValues) for (value in values) lines += "$key=\"$value\""
    for ((feature, enabled) in features) if (enabled && !feature.startsWith("dep:"))
        lines += "feature=\"$feature\""
    return lines.joinToString("\n")
}

/** The kinds `cargo metadata` lists for a target, as far as the module trees tell them apart. */
fun cargoKind(kind: TargetKind): String =
    when (kind) {
        is TargetKind.Test -> "test"
        is TargetKind.ExampleBin,
        is TargetKind.ExampleLib -> "example"
        is TargetKind.Bench -> "bench"
        is TargetKind.CustomBuild -> "custom-build"
        is TargetKind.Bin -> "bin"
        else -> "lib"
    }

/**
 * The workspace's Cargo targets, each with its cfg set, as the bindings' `moduleTree` takes them.
 */
fun cargoRoots(project: Project): List<ObjectNode> {
    val service = project.getService(CargoProjectsService::class.java) ?: return emptyList()
    return service.allProjects
        .mapNotNull { it.workspace }
        .flatMap { it.packages }
        .filter { it.origin == PackageOrigin.WORKSPACE }
        .flatMap { pkg -> pkg.targets.map { pkg.name to it } }
        .mapNotNull { (pkg, target) ->
            val root = target.crateRoot ?: return@mapNotNull null
            json
                .createObjectNode()
                .put("package", pkg)
                .put("name", target.name)
                .put("root", root.path)
                .put("cfg", cfgOf(psiFile(project, root)?.let(::crateOf)))
                .apply { putArray("kind").add(cargoKind(target.kind)) }
        }
        .distinctBy { it["root"].asText() }
}
