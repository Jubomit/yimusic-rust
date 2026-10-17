import React from "react";
import { pressable } from "../utils/a11y";
import { 
  ChevronLeft, 
  ChevronRight, 
  Sparkles, 
  Dumbbell, 
  Brain, 
  Coffee, 
  Car, 
  Zap, 
  Bell, 
  Crown,
  LogIn
} from "lucide-react";
import Avatar from "./Avatar";
import { MOOD_CATEGORIES } from "../data/mockData";
import { useAudioPlayer } from "../context/AudioPlayerContext";

export const Header = ({ selectedMood, setSelectedMood }) => {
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
      {/* Navegação Voltar / Avançar */}
      <div className="header-nav-arrows">
        <button className="nav-arrow-btn" title="Voltar">
          <ChevronLeft size={18} />
        </button>
        <button className="nav-arrow-btn disabled" title="Avançar">
          <ChevronRight size={18} />
        </button>
      </div>

      {/* Mood & Activity Filter Chips */}
      <div className="mood-chips-container custom-scrollbar-x">
        {MOOD_CATEGORIES.map((mood) => (
          <button
            key={mood.id}
            className={`mood-chip ${selectedMood === mood.id ? "active" : ""}`}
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

        <button className="icon-action-btn" title="Notificações de Novos Lançamentos">
          <Bell size={18} />
          <span className="notif-badge"></span>
        </button>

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
