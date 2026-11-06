import { useState } from "react";
import { User } from "lucide-react";

// Foto do perfil; sem URL (ou se falhar ao carregar) mostra um bonequinho padrão
export default function Avatar({ src, alt = "", className = "", size = 18 }) {
  const [failedSrc, setFailedSrc] = useState(null);

  if (!src || failedSrc === src) {
    return (
      <span className={`avatar-fallback ${className}`} role="img" aria-label={alt}>
        <User size={size} />
      </span>
    );
  }

  return (
    <img
      src={src}
      alt={alt}
      className={className}
      referrerPolicy="no-referrer"
      onError={() => setFailedSrc(src)}
    />
  );
}
