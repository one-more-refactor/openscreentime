import type { ReactNode } from "react";
import { Navigate, Route, Routes, useLocation } from "react-router-dom";
import { SessionProvider, useSession } from "./lib/session";
import { ToastProvider } from "./lib/toast";
import { Shell } from "./layout/Shell";
import { Wordmark } from "./components/Wordmark";
import { Login } from "./pages/Login";
import { Family } from "./pages/Family";
import { Person } from "./pages/Person";
import { Computers } from "./pages/Computers";
import { Settings } from "./pages/Settings";
import { Pair } from "./pages/Pair";
import { Approve } from "./pages/Approve";
import { Invite } from "./pages/Invite";
import { Kid } from "./pages/Kid";

/** Parent pages: no session → sign in, then come straight back here. */
function RequireAuth({ children }: { children: ReactNode }) {
  const { me, loading } = useSession();
  const { pathname } = useLocation();
  if (loading) {
    return (
      <div className="boot" aria-busy="true" aria-label="Signing in">
        <Wordmark size={1.375} />
      </div>
    );
  }
  if (!me) return <Navigate to="/login" replace state={{ from: pathname }} />;
  return <>{children}</>;
}

export function App() {
  return (
    <SessionProvider>
      <ToastProvider>
        <Routes>
          <Route path="/login" element={<Login />} />
          <Route path="/invite/:token" element={<Invite />} />
          {/* The kid's own page: a kid token, no session, no parent chrome. */}
          <Route path="/kid" element={<Kid />} />
          {/* Focused parent pages, often on a phone: no rail. */}
          <Route path="/pair/:code" element={<RequireAuth><Pair /></RequireAuth>} />
          <Route path="/approve/:id" element={<RequireAuth><Approve /></RequireAuth>} />
          <Route element={<RequireAuth><Shell /></RequireAuth>}>
            <Route index element={<Family />} />
            <Route path="/child/:key" element={<Person tab="today" />} />
            <Route path="/child/:key/activity" element={<Person tab="activity" />} />
            <Route path="/child/:key/rules" element={<Person tab="rules" />} />
            <Route path="/computers" element={<Computers />} />
            <Route path="/settings" element={<Settings />} />
          </Route>
          <Route path="*" element={<Navigate to="/" replace />} />
        </Routes>
      </ToastProvider>
    </SessionProvider>
  );
}
