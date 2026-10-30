import React from "react";
import { pressable } from "../utils/a11y";
import { 
  Sparkles, 
  Dumbbell, 
  Brain, 
  Coffee, 
  Car, 
  Zap, 
  Crown,
  LogIn
} from "lucide-react";
import Avatar from "./Avatar";
import { MOOD_CATEGORIES } from "../data/mockData";
import { useAudioPlayer } from "../context/AudioPlayerContext";

// showMoods: os chips só filtram a Início; nas outras abas o clique não mudaria nada na tela
export const Header = ({ selectedMood, setSelectedMood, showMoods = true }) => {
  const { userAccount, setShowAccountModal } = useAudioPlayer();

  const getIcon = (iconName) => {
    switch (iconName) {
      case "Dumbbell": return <Dumbbell size={14} />;
      case "Brain": return <Brain size={14} />;
      case "Coffee": return <Coffee size={14} />;
      case "Car": return <Car size={14} />;
      case "Zap": return <Zap size={14} />;
      default: return <Sparkles size={14} />;
    }
  };

  return (
    <header className="main-header">
      {/* Mood & Activity Filter Chips */}
      <div className="mood-chips-container custom-scrollbar-x">
        {showMoods && MOOD_CATEGORIES.map((mood) => (
          <button
            key={mood.id}
            className={`mood-chip ${selectedMood === mood.id ? "active" : ""}`}
            aria-pressed={selectedMood === mood.id}
            onClick={() => setSelectedMood(mood.id)}
          >
            {getIcon(mood.icon)}
            <span>{mood.label}</span>
          </button>
        ))}
      </div>

      {/* Usuário e Status de Notificação */}
      <div className="header-user-actions">
        {userAccount?.isPremium && (
          <div 
            className="premium-badge-pill" 
            title="Assinatura YouTube Music Premium Ativa"
            {...pressable(() => setShowAccountModal(true))}
            style={{ cursor: "pointer" }}
          >
            <Crown size={14} className="crown-icon" />
            <span>PREMIUM</span>
          </div>
        )}

        {userAccount?.isConnected ? (
          <div 
            className="user-profile-avatar-btn" 
            title={`Conectado como ${userAccount.name} • Clique para gerenciar conta`}
            aria-label="Gerenciar conta"
            {...pressable(() => setShowAccountModal(true))}
          >
            <Avatar src={userAccount.avatar} alt={userAccount.name} />
            <span className="user-online-pip"></span>
          </div>
        ) : (
          <button 
            className="header-login-btn"
            onClick={() => setShowAccountModal(true)}
            title="Vincular Conta do YouTube / Google"
          >
            <LogIn size={15} className="mr-1.5" />
            <span>Fazer Login</span>
          </button>
        )}
      </div>
    </header>
  );
};
