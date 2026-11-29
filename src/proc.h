#pragma once

#include <QString>
#include <QStringList>

// The result of one finished command. `ok` is false when the program could
// not start, timed out, or exited non-zero.
struct ProcResult {
    bool ok = false;
    int code = -1;
    QString out;
    QString err;
};

ProcResult runProc(const QString &program, const QStringList &args = {}, int timeoutMs = 10000,
                   const QByteArray &input = {});

// Runs a command without waiting for it, detached from the app.
bool startDetached(const QString &program, const QStringList &args = {});
