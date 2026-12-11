// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include <QtCore/QPointer>
#include <QtCore/QVariantMap>
#include <QtGui/QSyntaxHighlighter>
#include <QtGui/QTextCharFormat>
#include <QtQuick/QQuickTextDocument>

#include <array>

namespace texio {

/// Syntax highlighter for a QML TextEdit. The lexing happens in Rust
/// (texio_core::highlight); this class only applies the resulting spans.
class LatexHighlighter : public QSyntaxHighlighter
{
    Q_OBJECT
    Q_PROPERTY(QQuickTextDocument* document READ quickDocument WRITE setQuickDocument NOTIFY quickDocumentChanged)
    /// Map from token kind ("comment", "command", …) to color.
    Q_PROPERTY(QVariantMap colors READ colors WRITE setColors NOTIFY colorsChanged)

public:
    explicit LatexHighlighter(QObject* parent = nullptr);

    QQuickTextDocument* quickDocument() const;
    void setQuickDocument(QQuickTextDocument* document);

    QVariantMap colors() const;
    void setColors(const QVariantMap& colors);

Q_SIGNALS:
    void quickDocumentChanged();
    void colorsChanged();

protected:
    void highlightBlock(const QString& text) override;

private:
    QPointer<QQuickTextDocument> m_quickDocument;
    QVariantMap m_colors;
    std::array<QTextCharFormat, 8> m_formats;
};

/// Registers the native QML types under the `texio.native` import.
void registerTexioTypes();

} // namespace texio
