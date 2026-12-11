// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include <QtCore/QObject>
#include <QtCore/QString>
#include <QtQuick/QQuickWindow>

namespace texio {

// Dev aid for screenshots: renders a whole window, popups included (Item::grabToImage only
// sees one item tree and misses the overlay layer).
class WindowGrabber : public QObject
{
    Q_OBJECT
public:
    using QObject::QObject;
    Q_INVOKABLE bool grab(QQuickWindow *window, const QString &path) const;
};

} // namespace texio
