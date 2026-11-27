package kaalang.rustrover

import com.intellij.codeInsight.navigation.actions.TypeDeclarationProvider
import com.intellij.lang.ExpressionTypeProvider
import com.intellij.lang.LanguageExpressionTypes
import com.intellij.openapi.application.ReadAction
import com.intellij.openapi.project.Project
import com.intellij.openapi.util.text.StringUtil
import com.intellij.psi.PsiElement
import com.intellij.psi.PsiFile
import com.intellij.psi.PsiNameIdentifierOwner
import com.intellij.psi.PsiPolyVariantReference
import com.intellij.psi.util.PsiTreeUtil
import org.rust.lang.core.macros.findExpansionElements
import org.rust.lang.core.macros.findNavigationTargetIfMacroExpansion
import org.rust.lang.core.psi.RsLetDecl
import org.rust.lang.core.psi.RsSelfParameter
import org.rust.lang.core.psi.RsValueParameter

// What RustRover's engine knows at a place of a `#[kaa]` item. The platform
// reads such an item as written: a block's binding is the closure it is
// written as, and a relationship target is no path at all. The Rust plugin
// maps a token into the macro's expansion, where both resolve, but only a
// token the expansion copies from the source: a wire's capture, not the
// binding of its producer, which the expansion renames.

/**
 * Reads `read` once RustRover has indexed the project and committed the documents, whose text the
 * page counts its offsets in; never on the UI thread.
 */
fun <T> smartRead(project: Project, read: () -> T): T =
    ReadAction.nonBlocking<T>(read)
        .inSmartMode(project)
        .withDocumentsCommitted(project)
        .executeSynchronously()

/** The elements the expansion copies the token at `offset` of `file` into. */
private fun copies(file: PsiFile, offset: Int): List<PsiElement> =
    file.findElementAt(offset)?.findExpansionElements().orEmpty()

/** An element of an expansion as the source declares it. */
private fun source(element: PsiElement): PsiElement =
    element.findNavigationTargetIfMacroExpansion() ?: element

private fun resolve(file: PsiFile, offset: Int): List<PsiElement> =
    when (val reference = file.findReferenceAt(offset)) {
        null -> emptyList()
        is PsiPolyVariantReference -> reference.multiResolve(false).mapNotNull { it.element }
        else -> listOfNotNull(reference.resolve())
    }

/** Where the name at `offset` of `file` leads, in the source. */
fun definitions(file: PsiFile, offset: Int): List<PsiElement> =
    resolve(file, offset)
        .ifEmpty {
            copies(file, offset).flatMap { resolve(it.containingFile, it.textRange.startOffset) }
        }
        .map(::source)
        .distinct()

/** The binding a wire's capture at `offset` makes in the expansion. */
private fun captured(file: PsiFile, offset: Int): PsiNameIdentifierOwner? =
    copies(file, offset).firstNotNullOfOrNull { copy ->
        (copy.parent as? PsiNameIdentifierOwner)?.takeIf { it.nameIdentifier == copy }
    }

/**
 * The type of the wire bound at `offset`, as the editor's type info writes it: at a capture in
 * `captures`, or at the binding itself when it is a parameter, which the platform reads as written.
 */
fun wireType(file: PsiFile, offset: Int, captures: List<Int>): String? =
    captures.firstNotNullOfOrNull { captured(file, it)?.let(::capturedType) }
        ?: file.findElementAt(offset)?.takeIf(::isParameter)?.let(::typeAt)

/** The type of the wire a capture's binding holds: a borrow binds a reference to it. */
private fun capturedType(binding: PsiNameIdentifierOwner): String? {
    val type = binding.nameIdentifier?.let(::typeAt) ?: return null
    val value = PsiTreeUtil.getParentOfType(binding, RsLetDecl::class.java)?.expr?.text.orEmpty()
    return if (value.startsWith("&")) referent(type) else type
}

/** The type a reference type refers to: `i32` for `&mut i32`. */
fun referent(type: String): String =
    type.removePrefix("&").trimStart().removePrefix("mut ").trimStart()

/**
 * Whether `element` lies in a parameter, not in a block's binding, which the platform reads as a
 * closure.
 */
private fun isParameter(element: PsiElement): Boolean =
    PsiTreeUtil.getParentOfType(
        element,
        RsValueParameter::class.java,
        RsSelfParameter::class.java,
    ) != null

private fun typeAt(name: PsiElement): String? =
    LanguageExpressionTypes.INSTANCE.allForLanguage(name.language).firstNotNullOfOrNull { any ->
        @Suppress("UNCHECKED_CAST") val provider = any as ExpressionTypeProvider<PsiElement>
        provider.getExpressionsAt(name).firstOrNull()?.let {
            typeText(provider.getInformationHint(it))
        }
    }

/** A type info hint as plain text, `null` for a type the engine has not inferred. */
fun typeText(hint: String): String? =
    StringUtil.unescapeXmlEntities(hint.replace(Regex("<[^>]*>"), "")).trim().takeUnless {
        it.isEmpty() || "<unknown>" in it
    }

/** The declarations of the type of the wire bound at `offset`, through its `captures`. */
fun typeDeclarations(file: PsiFile, offset: Int, captures: List<Int>): List<PsiElement> {
    // A parameter needs no expansion, and a binding the expansion renames has
    // the closure's type, which declares nothing.
    val symbols =
        captures.mapNotNull { captured(file, it) } +
            listOfNotNull(file.findElementAt(offset)?.parent)
    return symbols
        .asSequence()
        .map { symbol ->
            TypeDeclarationProvider.EP_NAME.extensionList
                .firstNotNullOfOrNull { provider ->
                    provider.getSymbolTypeDeclarations(symbol)?.takeIf { it.isNotEmpty() }
                }
                .orEmpty()
        }
        .firstOrNull { it.isNotEmpty() }
        .orEmpty()
        .map(::source)
        .distinct()
}

/** Where a declaration stands: its file and its name. */
fun identity(element: PsiElement): Pair<String?, Int> =
    element.containingFile?.virtualFile?.path to
        ((element as? PsiNameIdentifierOwner)?.nameIdentifier ?: element).textRange.startOffset
